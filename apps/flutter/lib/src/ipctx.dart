// I.P. 包（.ipctx，docs/ip/desktop.md 第 5 节）：选文件和交给内核之前的粗查。
// 真正的检查、预览和写入都在内核里做（pack_client.dart）；这里只挡明显选错的文件。

import 'dart:io';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';

import 'l10n/l10n.dart';

/// 去哪下载 I.P. 包。和桌面版的安装包一起放在 GitHub Releases（desktop.md 第 10 节）。
const packDownloads = 'https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases';

/// 包解开合计不能超过这么大（desktop.md 5.4），压缩着就超了的不用再看。
const maxPackBytes = 200 * 1024 * 1024;

class PackFile {
  const PackFile(this.name, this.bytes);

  final String name;
  final int bytes;
}

typedef PackPicker = Future<XFile?> Function();

/// 系统的选文件框；取消时为 null。
Future<XFile?> pickPackWithSystemDialog() => openFile(
  acceptedTypeGroups: [
    XTypeGroup(label: tr('I.P. 包'), extensions: const ['ipctx']),
  ],
);

/// 把导出的包存到人选的地方，回存在哪；人取消时为 null。
typedef PackSaver = Future<String?> Function(String suggestedName, Uint8List bytes);

Future<String?> savePackWithSystemDialog(String suggestedName, Uint8List bytes) async {
  final to = await getSaveLocation(
    suggestedName: suggestedName,
    acceptedTypeGroups: [
      XTypeGroup(label: tr('I.P. 包'), extensions: const ['ipctx']),
    ],
  );
  if (to == null) return null;
  // Linux 的保存框不补后缀，没有后缀的文件导入时选不中。
  final path = to.path.toLowerCase().endsWith('.ipctx') ? to.path : '${to.path}.ipctx';
  await File(path).writeAsBytes(bytes, flush: true);
  return path;
}

/// 看一眼是不是 I.P. 包：后缀、大小、zip 的开头。不是时抛 [FormatException]，`message` 是给人看的话。
Future<PackFile> inspectPack(XFile file) async {
  if (!file.name.toLowerCase().endsWith('.ipctx')) {
    throw FormatException(tr('「{name}」不是 I.P. 包，要选后缀是 .ipctx 的文件', {'name': file.name}));
  }
  final bytes = await file.length();
  if (bytes > maxPackBytes) {
    throw FormatException(tr('「{name}」太大了，I.P. 包最大 {n} MB', {'name': file.name, 'n': maxPackBytes ~/ 1024 ~/ 1024}));
  }
  final head = [for (final part in await file.openRead(0, 4).toList()) ...part];
  if (head.length < 4 || head[0] != 0x50 || head[1] != 0x4b || head[2] != 3 || head[3] != 4) {
    throw FormatException(tr('「{name}」的内容不是 I.P. 包，可能没下载完整', {'name': file.name}));
  }
  return PackFile(file.name, bytes);
}
