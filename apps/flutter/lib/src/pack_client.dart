// 导入、导出 I.P. 包的 HTTP 接口（docs/ip/desktop.md 5.5）。规则和 `/ws` 一样：带令牌，要“管理”权限。
// 包可能有几十 MB，所以不走 `/ws`。检查、比较和写入都在内核里做，这里只传文件、读结果。

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart' show XFile;

import 'host.dart';
import 'l10n/l10n.dart';
import 'protocol/models.dart' show Json;

/// `message` 是给人看的话。
class PackError implements Exception {
  const PackError(this.message);
  final String message;

  @override
  String toString() => message;
}

/// 导出时查到像密钥的内容，没有导出。
class PackSecrets extends PackError {
  const PackSecrets(super.message, this.findings);
  final List<PackFinding> findings;
}

/// 哪里有像密钥的内容、有几处。
class PackFinding {
  PackFinding.fromJson(Json j) : place = _s(j, 'place'), count = _n(j, 'count');
  final String place;
  final int count;
}

/// 导入时的一项（岗位、员工、规则……）会怎么样。
class PackItem {
  PackItem.fromJson(Json j) : key = _s(j, 'key'), title = _s(j, 'title'), state = _s(j, 'state');

  /// 选的时候用它指这一项。
  final String key;
  final String title;

  /// `new`、`update`、`same`、`kept`、`conflict`、`removed`、`gone`、`skipped`。
  final String state;

  /// 要人选“用包里的”还是“留本机的”。
  bool get asks => state == 'conflict' || state == 'removed';
}

class PackRole {
  PackRole.fromJson(Json j)
    : id = _s(j, 'id'),
      name = _s(j, 'name'),
      description = _s(j, 'description'),
      model = _s(j, 'model'),
      uses = _s(j, 'uses'),
      budget = (j['budget_per_day_usd'] as num?)?.toDouble(),
      agents = _n(j, 'agents'),
      agentsWithTools = _n(j, 'agents_with_tools');

  final String id;
  final String name;

  /// 整段说明，会进这个岗位的提示词。
  final String description;

  /// 包里写的模型，和在这台电脑上实际用的。
  final String model;
  final String uses;
  final double? budget;
  final int agents;
  final int agentsWithTools;
}

/// 包里的岗位要用、这台电脑还没接的外部工具。
class PackTool {
  PackTool.fromJson(Json j)
    : id = _s(j, 'id'),
      purpose = _s(j, 'purpose'),
      homepage = j['homepage'] as String?,
      roles = _strings(j, 'roles');

  final String id;
  final String purpose;
  final String? homepage;
  final List<String> roles;
}

/// 没导入的东西和原因。
class PackSkip {
  PackSkip.fromJson(Json j) : what = _s(j, 'what'), why = _s(j, 'why');
  final String what;
  final String why;
}

/// 包里的团队上下文会怎么样。
class PackContext {
  PackContext.fromJson(Json j)
    : added = _titles(j, 'added'),
      updated = _titles(j, 'updated'),
      kept = _titles(j, 'kept'),
      conflicts = _titles(j, 'conflicts'),
      gone = _titles(j, 'gone'),
      unchanged = _n(j, 'unchanged'),
      assets = _n(j, 'assets'),
      skipped = _list(j, 'skipped', PackSkip.fromJson);

  final List<String> added;
  final List<String> updated;
  final List<String> kept;

  /// 两边都改过的，包里的做成提议。
  final List<String> conflicts;
  final List<String> gone;
  final int unchanged;
  final int assets;
  final List<PackSkip> skipped;

  int get total => added.length + updated.length + kept.length + conflicts.length + unchanged;

  static List<String> _titles(Json j, String key) => _list(j, key, (i) => _s(i, 'title'));
}

/// 导入会做什么，或者做了什么：预览和结果是同一个样子。
class PackReport {
  PackReport.fromJson(Json j)
    : name = _s(j, 'name'),
      exportedMs = _n(j, 'exported_ms'),
      previousMs = (j['previous_ms'] as num?)?.toInt(),
      schedules = _n(j, 'schedules'),
      roles = _list(j, 'roles', PackRole.fromJson),
      items = _list(j, 'items', PackItem.fromJson),
      context = j['context'] == null ? null : PackContext.fromJson(j['context'] as Json),
      missingTools = _list(j, 'missing_tools', PackTool.fromJson),
      unpriced = {for (final m in _list(j, 'missing_prices', (m) => (_s(m, 'model'), _s(m, 'role')))) m.$1: <String>[]},
      skipped = _list(j, 'skipped', PackSkip.fromJson),
      leftOut = _strings(j, 'left_out'),
      notes = _strings(j, 'notes') {
    for (final (model, role) in _list(j, 'missing_prices', (m) => (_s(m, 'model'), _s(m, 'role')))) {
      unpriced[model]!.add(role);
    }
  }

  final String name;
  final int exportedMs;

  /// 上次导入同一来源的时间。
  final int? previousMs;
  final int schedules;
  final List<PackRole> roles;
  final List<PackItem> items;
  final PackContext? context;
  final List<PackTool> missingTools;

  /// 没有价格的模型，和因此没有每日预算的岗位。
  final Map<String, List<String>> unpriced;
  final List<PackSkip> skipped;
  final List<String> leftOut;
  final List<String> notes;

  int get agents => roles.fold(0, (n, r) => n + r.agents);
}

/// 每百万 token 的美元价。
class PackPrice {
  const PackPrice(this.input, this.output);
  final double input;
  final double output;
}

/// 导出以前给人看的：包里会有什么。
class PackContents {
  PackContents.fromJson(Json j)
    : roles = _strings(j, 'roles'),
      agents = _n(j, 'agents'),
      schedules = _n(j, 'schedules'),
      memories = _n(j, 'memories'),
      context = _n(j, 'context'),
      findings = _list(j, 'findings', PackFinding.fromJson),
      leftOut = _strings(j, 'left_out'),
      notes = _strings(j, 'notes');

  final List<String> roles;
  final int agents;
  final int schedules;
  final int memories;
  final int context;
  final List<PackFinding> findings;
  final List<String> leftOut;
  final List<String> notes;
}

typedef PackClientFactory = PackClient Function(HostAddress host, String token);

class PackClient {
  PackClient(this.host, this.token);

  final HostAddress host;
  final String token;

  /// 传整个文件，内核检查和比较，什么都不写。回的 id 在 [import] 里用。
  Future<(String, PackReport)> preview(XFile file) async {
    final j = await _json(
      'POST',
      '/pack/preview',
      type: ContentType.binary,
      length: await file.length(),
      body: file.openRead(),
    );
    return (_s(j, 'id'), PackReport.fromJson(j['report'] as Json));
  }

  /// 写入。[take] 是选了“用包里的”那几项。回写了什么、备份在哪；内核重启以后才生效。
  Future<(PackReport, String)> import(
    String id, {
    Set<String> take = const {},
    Map<String, PackPrice> prices = const {},
  }) async {
    final j = await _json(
      'POST',
      '/pack/import',
      body: _encode({
        'id': id,
        'choices': {
          'take': [...take],
          'prices': {
            for (final MapEntry(:key, :value) in prices.entries) key: {'input': value.input, 'output': value.output},
          },
        },
      }),
    );
    return (PackReport.fromJson(j['report'] as Json), _s(j, 'backup'));
  }

  Future<PackContents> contents() async => PackContents.fromJson(await _json('GET', '/pack/export'));

  /// 回整个包的内容。查到像密钥的内容、又没说 [redact] 时抛 [PackSecrets]。
  Future<Uint8List> export(String name, {bool redact = false}) =>
      _send('POST', '/pack/export', body: _encode({'name': name, 'redact': redact}));

  Stream<List<int>> _encode(Json body) => Stream.value(utf8.encode(jsonEncode(body)));

  Future<Json> _json(String method, String path, {ContentType? type, int? length, Stream<List<int>>? body}) async {
    final bytes = await _send(method, path, type: type, length: length, body: body);
    try {
      return jsonDecode(utf8.decode(bytes)) as Json;
    } catch (_) {
      throw PackError(tr('内核的回复看不懂'));
    }
  }

  Future<Uint8List> _send(String method, String path, {ContentType? type, int? length, Stream<List<int>>? body}) async {
    // 写入要先备份再提交，大的团队上下文要一会儿；真卡住了也不能让人一直等。
    const limit = Duration(minutes: 5);
    final http = HttpClient()..connectionTimeout = const Duration(seconds: 15);
    try {
      final req = await http.openUrl(method, host.origin.replace(path: path));
      req.headers.set(HttpHeaders.authorizationHeader, 'Bearer $token');
      if (body != null) {
        req.headers.contentType = type ?? ContentType.json;
        if (length != null) req.contentLength = length;
        await req.addStream(body).timeout(limit);
      }
      final res = await req.close().timeout(limit);
      final out = BytesBuilder(copy: false);
      await res.forEach(out.add).timeout(limit);
      final bytes = out.takeBytes();
      if (res.statusCode == 200) return bytes;
      throw _failure(res.statusCode, bytes);
    } on TimeoutException {
      throw PackError(tr('等内核的回复超时了'));
    } on SocketException catch (e) {
      throw PackError(tr('连不上主机：{message}', {'message': e.osError?.message ?? e.message}));
    } on HttpException catch (e) {
      throw PackError(tr('连不上主机：{message}', {'message': e.message}));
    } on HandshakeException {
      throw PackError(tr('HTTPS 证书校验没通过。App 不会跳过证书校验，请检查主机的证书'));
    } finally {
      http.close(force: true);
    }
  }

  static PackError _failure(int status, Uint8List bytes) {
    try {
      final j = jsonDecode(utf8.decode(bytes)) as Json;
      final error = _s(j, 'error');
      if (j['findings'] != null) return PackSecrets(error, _list(j, 'findings', PackFinding.fromJson));
      if (error.isNotEmpty) return PackError(error);
    } catch (_) {
      // 不是这套接口的回复，按状态码说。
    }
    return PackError(switch (status) {
      404 || 405 => tr('这台主机的版本不支持导入和导出 I.P. 包'),
      _ => tr('没成功（HTTP {status}）', {'status': status}),
    });
  }
}

String _s(Json j, String key) => j[key] as String? ?? '';
int _n(Json j, String key) => (j[key] as num?)?.toInt() ?? 0;
List<String> _strings(Json j, String key) => [for (final v in j[key] as List? ?? const []) v as String];
List<T> _list<T>(Json j, String key, T Function(Json) of) => [
  for (final v in j[key] as List? ?? const []) of(v as Json),
];
