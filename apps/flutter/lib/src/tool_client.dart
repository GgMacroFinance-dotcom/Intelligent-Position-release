// “模型”和“工具”页的管理接口。主机提供只读价格与工具状态，本机内核另提供价格编辑和工具试连。

import 'dart:convert';

import 'desktop/pricing.dart';
import 'host.dart';
import 'host_http.dart';
import 'l10n/l10n.dart';
import 'local_tools.dart';
import 'protocol/wire.dart' show HostStatus;

typedef Json = Map<String, dynamic>;

enum ToolState {
  connected,
  connecting,

  /// 没连上，内核过一会儿自己再试。
  retrying,

  /// 没连上，这次不再试。
  failed,
}

/// 内核接着的一个 MCP 服务器。
class ToolServer {
  ToolServer.fromJson(Json j)
    : id = j['id'] as String,
      fromApp = j['app'] as bool,
      state = ToolState.values.asNameMap()[j['state']] ?? ToolState.failed,
      error = j['error'] as String? ?? '',
      roles = _strings(j, 'roles'),
      tools = _strings(j, 'tools');

  final String id;

  /// 在“工具”页接的；不是的话写在 ip.yaml 里，这里改不了。
  final bool fromApp;
  final ToolState state;
  final String error;

  /// 为空表示所有岗位。
  final List<String> roles;

  /// 为空表示服务器有什么给什么。
  final List<String> tools;
}

/// 一个 I.P. 包声明的一项。文字都是包里写的，只当普通文字显示。
class ToolNeed {
  ToolNeed.fromJson(Json j)
    : id = j['id'] as String,
      pack = j['pack'] as String? ?? '',
      purpose = j['purpose'] as String? ?? '',
      homepage = j['homepage'] as String?,
      roles = _strings(j, 'roles'),
      tools = _strings(j, 'tools'),
      gaps = {for (final g in j['gaps'] as List) (g as Json)['role'] as String: _strings(g, 'tools')};

  final String id;
  final String pack;
  final String purpose;
  final String? homepage;
  final List<String> roles;
  final List<String> tools;

  /// 还用不了的岗位，和各自拿不到的工具。
  final Map<String, List<String>> gaps;
}

class ToolsView {
  ToolsView.fromJson(Json j)
    : servers = [for (final s in j['servers'] as List) ToolServer.fromJson(s as Json)],
      needs = [for (final n in j['needs'] as List) ToolNeed.fromJson(n as Json)];

  final List<ToolServer> servers;
  final List<ToolNeed> needs;

  ToolServer? server(String id) => servers.where((s) => s.id == id).firstOrNull;

  /// 声明了 [id] 的几个包（多半只有一个）。
  List<ToolNeed> needsOf(String id) => [
    for (final n in needs)
      if (n.id == id) n,
  ];

  /// 还缺着的，按名字排。
  List<String> get missing => _ids((n) => n.gaps.isNotEmpty);

  /// 这个岗位缺哪些。
  List<String> missingFor(String role) => _ids((n) => n.gaps.containsKey(role));

  /// 还有没有结果的，过一会儿要再问一次。
  bool get settling => servers.any((s) => s.state == ToolState.connecting || s.state == ToolState.retrying);

  List<String> _ids(bool Function(ToolNeed) test) => {for (final n in needs.where(test)) n.id}.toList()..sort();
}

/// 试连时服务器列出的一个工具。
class ListedTool {
  ListedTool.fromJson(Json j) : name = j['name'] as String, description = j['description'] as String? ?? '';

  final String name;
  final String description;
}

typedef ToolClientFactory = ToolClient Function(HostAddress host, String token);

class ToolClient {
  const ToolClient(this.host, this.token);

  final HostAddress host;
  final String token;

  /// 本机内核的资源用量接口（Windows、macOS、Linux），和工具页共用受管理权限保护的 HTTP 连接。
  Future<HostStatus> hostStatus() async =>
      HostStatus.fromJson(await _json('GET', '/host-status', limit: const Duration(seconds: 5)));

  /// 仅本机管理令牌。候选配置只有端点、地址和模型名，不发密钥。
  Future<Pricing> pricing({
    Map<String, String>? candidate,
    List<Map<String, String>> additional = const [],
    PriceChanges edits = const {},
    bool save = false,
  }) async => Pricing.fromJson(
    await _json(
      'POST',
      '/pricing',
      body: {
        'candidate': ?candidate,
        if (additional.isNotEmpty) 'additional': additional,
        'edits': edits,
        'save': save,
      },
      limit: const Duration(seconds: 10),
    ),
  );

  Future<Pricing> hostPrices() async =>
      Pricing.fromJson(await _json('GET', '/model-prices', limit: const Duration(seconds: 10)));

  Future<ToolsView> view() async =>
      ToolsView.fromJson(await _json('GET', '/tools', limit: const Duration(seconds: 15)));

  /// 连一次，列出工具。没连上时抛 [HostHttpError]，写着原因。本机程序会真的跑起来，所以先要人确认。
  Future<List<ListedTool>> test(LocalTool tool, {Future<void>? cancel}) async {
    final (server, secrets) = tool.forKernel('T');
    final j = await _json(
      'POST',
      '/tools/test',
      body: {'id': tool.id, 'server': server, 'secrets': secrets},
      // 内核握手和列工具各最多等 120 秒：第一次跑 npx、uvx 要先下载。
      limit: const Duration(minutes: 5),
      cancel: cancel,
    );
    return [for (final t in j['tools'] as List) ListedTool.fromJson(t as Json)];
  }

  Future<Json> _json(String method, String path, {Json? body, required Duration limit, Future<void>? cancel}) async {
    final (status, bytes) = await HostHttp(host, token).send(
      method,
      path,
      body: body == null ? null : Stream.value(utf8.encode(jsonEncode(body))),
      limit: limit,
      cancel: cancel,
    );
    Json? j;
    try {
      j = jsonDecode(utf8.decode(bytes)) as Json;
    } catch (_) {
      // 不是这套接口的回复，下面按状态码说。
    }
    if (status == 200 && j != null) return j;
    throw HostHttpError(j?['error'] as String? ?? tr('没成功（HTTP {status}）', {'status': status}));
  }
}

List<String> _strings(Json j, String key) => [for (final v in j[key] as List? ?? const []) v as String];
