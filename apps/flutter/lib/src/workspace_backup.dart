// 桌面版工作区的完整备份、恢复与换机迁移（.ipbak，docs/ip/desktop.md 4.3）。
// 备份包含数据库、团队上下文仓库、员工工作目录与 ip.yaml，不含系统安全存储里的模型 key 与工具凭据。

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';

import 'host.dart';
import 'host_http.dart';
import 'l10n/l10n.dart';
import 'protocol/models.dart' show Json;

/// 备份文件体积上限（512 MiB），与内核的 `MAX_ARCHIVE_BYTES` 一致。
const maxBackupBytes = 512 * 1024 * 1024;

class BackupError implements Exception {
  const BackupError(this.message);
  final String message;

  @override
  String toString() => message;
}

class WorkspaceSummary {
  WorkspaceSummary.fromJson(Json j)
    : desktopVersion = _s(j, 'desktop_version'),
      ipDbBytes = _n(j, 'ip_db_bytes'),
      tcmsDbBytes = _n(j, 'tcms_db_bytes'),
      hasIpYaml = j['has_ip_yaml'] == true,
      contextFiles = _n(j, 'context_files'),
      dataFiles = _n(j, 'data_files'),
      totalBytes = _n(j, 'total_bytes'),
      busyAgents = _strings(j, 'busy_agents');

  final String desktopVersion;
  final int ipDbBytes;
  final int tcmsDbBytes;
  final bool hasIpYaml;
  final int contextFiles;
  final int dataFiles;
  final int totalBytes;
  final List<String> busyAgents;
}

class RestorePreview {
  RestorePreview.fromJson(Json j)
    : id = _s(j, 'id'),
      exportedMs = _n(j, 'exported_ms'),
      desktopVersion = _s(j, 'desktop_version'),
      ipSchema = (j['ip_schema'] as num?)?.toInt(),
      tcmsSchema = (j['tcms_schema'] as num?)?.toInt(),
      hasIpYaml = j['has_ip_yaml'] == true,
      contextFiles = _n(j, 'context_files'),
      dataFiles = _n(j, 'data_files'),
      fileCount = _n(j, 'file_count'),
      totalBytes = _n(j, 'total_bytes'),
      notes = _strings(j, 'notes');

  final String id;
  final int exportedMs;
  final String desktopVersion;
  final int? ipSchema;
  final int? tcmsSchema;
  final bool hasIpYaml;
  final int contextFiles;
  final int dataFiles;
  final int fileCount;
  final int totalBytes;
  final List<String> notes;
}

typedef BackupPicker = Future<XFile?> Function();
typedef BackupSaver = Future<String?> Function(String suggestedName, Uint8List bytes);
typedef BackupClientFactory = BackupClient Function(HostAddress host, String token);

Future<XFile?> pickBackupWithSystemDialog() => openFile(
  acceptedTypeGroups: [
    XTypeGroup(label: tr('工作区备份'), extensions: const ['ipbak']),
  ],
);

Future<String?> saveBackupWithSystemDialog(String suggestedName, Uint8List bytes) async {
  final to = await getSaveLocation(
    suggestedName: suggestedName,
    acceptedTypeGroups: [
      XTypeGroup(label: tr('工作区备份'), extensions: const ['ipbak']),
    ],
  );
  if (to == null) return null;
  final path = to.path.toLowerCase().endsWith('.ipbak') ? to.path : '${to.path}.ipbak';
  await File(path).writeAsBytes(bytes, flush: true);
  return path;
}

String suggestedBackupFileName({DateTime? now}) {
  final d = now ?? DateTime.now();
  String two(int v) => v.toString().padLeft(2, '0');
  return 'OpenIP-Partner-backup-${d.year}${two(d.month)}${two(d.day)}-${two(d.hour)}${two(d.minute)}.ipbak';
}

/// 传给内核之前的粗查：后缀、大小和 zip 魔数。
Future<int> inspectBackupFile(XFile file) async {
  if (!file.name.toLowerCase().endsWith('.ipbak')) {
    throw FormatException(tr('「{name}」不是工作区备份文件，要选后缀是 .ipbak 的文件', {'name': file.name}));
  }
  final bytes = await file.length();
  if (bytes > maxBackupBytes) {
    throw FormatException(tr('「{name}」太大了，工作区备份最大 {n} MB', {'name': file.name, 'n': maxBackupBytes ~/ 1024 ~/ 1024}));
  }
  final head = [for (final part in await file.openRead(0, 4).toList()) ...part];
  if (head.length < 4 || head[0] != 0x50 || head[1] != 0x4b || head[2] != 3 || head[3] != 4) {
    throw FormatException(tr('「{name}」的内容不是有效的工作区备份，可能已经损坏', {'name': file.name}));
  }
  return bytes;
}

/// 把字节数转成易读字符串。
String formatBackupSize(int bytes) {
  if (bytes < 1024) return '$bytes B';
  if (bytes < 1024 * 1024) return '${(bytes / 1024).toStringAsFixed(1)} KiB';
  if (bytes < 1024 * 1024 * 1024) return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';
  return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(2)} GiB';
}

class BackupClient {
  const BackupClient(this.host, this.token);

  final HostAddress host;
  final String token;

  Future<WorkspaceSummary> summary() async => WorkspaceSummary.fromJson(await _json('GET', '/workspace/backup'));

  Future<Uint8List> exportBackup() => _send('POST', '/workspace/backup');

  Future<RestorePreview> previewRestore(XFile file) async {
    final j = await _json(
      'POST',
      '/workspace/restore/preview',
      type: ContentType.binary,
      length: await file.length(),
      body: file.openRead(),
    );
    return RestorePreview.fromJson(j);
  }

  /// 暂存恢复内容并返回恢复前自动备份的目录路径；调用方随后应重启内核生效。
  Future<String> restore(String id) async {
    final j = await _json('POST', '/workspace/restore', body: Stream.value(utf8.encode(jsonEncode({'id': id}))));
    return _s(j, 'backup');
  }

  Future<Json> _json(String method, String path, {ContentType? type, int? length, Stream<List<int>>? body}) async {
    final bytes = await _send(method, path, type: type, length: length, body: body);
    try {
      return jsonDecode(utf8.decode(bytes)) as Json;
    } catch (_) {
      throw BackupError(tr('内核的回复看不懂'));
    }
  }

  Future<Uint8List> _send(String method, String path, {ContentType? type, int? length, Stream<List<int>>? body}) async {
    const limit = Duration(minutes: 10);
    final int status;
    final Uint8List bytes;
    try {
      (status, bytes) = await HostHttp(
        host,
        token,
      ).send(method, path, type: type, length: length, body: body, limit: limit);
    } on HostHttpError catch (e) {
      throw BackupError(e.message);
    }
    if (status == 200) return bytes;
    throw _failure(status, bytes);
  }

  static BackupError _failure(int status, Uint8List bytes) {
    try {
      final j = jsonDecode(utf8.decode(bytes)) as Json;
      final error = _s(j, 'error');
      if (error.isNotEmpty) return BackupError(error);
    } catch (_) {}
    return BackupError(switch (status) {
      404 || 405 => tr('当前内核版本不支持工作区备份与恢复'),
      _ => tr('没成功（HTTP {status}）', {'status': status}),
    });
  }
}

String _s(Json j, String key) => j[key] as String? ?? '';
int _n(Json j, String key) => (j[key] as num?)?.toInt() ?? 0;
List<String> _strings(Json j, String key) => [for (final v in j[key] as List? ?? const []) v as String];
