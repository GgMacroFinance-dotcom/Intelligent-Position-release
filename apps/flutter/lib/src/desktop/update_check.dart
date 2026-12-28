// 查新版（docs/ip/desktop.md 第 10 节）：人在“设置 → 关于”里点了才查，不在后台查，也不自己下载安装。
// 只读 GitHub 公开的 Release 列表，不带任何和用户有关的内容。

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import '../product.dart';

const _repo = 'GgMacroFinance-dotcom/Intelligent-Position-release';

/// 这个产品的 Release 标签。同一个仓库还发别的东西，标签不是这个开头。
final _tag = RegExp(
  '^${RegExp.escape(kReleaseTag)}'
  r'(\d+)\.(\d+)\.(\d+)$',
);

class NewRelease {
  const NewRelease(this.version);

  final String version;

  /// 自己拼地址，不用回复里给的。
  String get url => 'https://github.com/$_repo/releases/tag/$kReleaseTag$version';
}

typedef UpdateChecker = Future<NewRelease?> Function();

/// 有比 [current] 新的正式版就返回它，没有时为 null；连不上、看不懂时抛异常。
Future<NewRelease?> checkForUpdate({
  String current = kAppVersion,
  Uri? api,
  Duration timeout = const Duration(seconds: 15),
}) async {
  final client = HttpClient()
    ..connectionTimeout = const Duration(seconds: 10)
    ..findProxy = HttpClient.findProxyFromEnvironment;
  try {
    return await () async {
      final req = await client.getUrl(api ?? Uri.parse('https://api.github.com/repos/$_repo/releases?per_page=50'));
      req.headers.set(HttpHeaders.acceptHeader, 'application/vnd.github+json');
      final res = await req.close();
      final body = await res.transform(const Utf8Decoder(allowMalformed: true)).join();
      if (res.statusCode != 200) throw HttpException('HTTP ${res.statusCode}');
      return newerRelease(jsonDecode(body), current);
    }().timeout(timeout);
  } finally {
    client.close(force: true);
  }
}

/// 从 GitHub 的 Release 列表里挑版本最高的正式版；草稿和预发布不算。
NewRelease? newerRelease(Object? releases, String current) {
  if (releases is! List) throw const FormatException('not a release list');
  var best = _parts('$kReleaseTag$current') ?? (throw FormatException('bad version', current));
  NewRelease? found;
  for (final r in releases) {
    if (r is! Map || r['draft'] == true || r['prerelease'] == true) continue;
    final tag = r['tag_name'];
    final parts = tag is String ? _parts(tag) : null;
    if (parts == null || !_newer(parts, best)) continue;
    best = parts;
    found = NewRelease(parts.join('.'));
  }
  return found;
}

List<int>? _parts(String tag) {
  final m = _tag.firstMatch(tag);
  return m == null ? null : [for (var i = 1; i <= 3; i++) int.parse(m[i]!)];
}

bool _newer(List<int> a, List<int> b) {
  for (var i = 0; i < 3; i++) {
    if (a[i] != b[i]) return a[i] > b[i];
  }
  return false;
}
