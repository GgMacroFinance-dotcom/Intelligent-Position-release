// 用户在“工具”页自己接的 MCP 服务器（docs/ip/desktop.md 7.3）：怎么接、给谁用。
//
// 整份存在系统的安全存储里（里面有令牌），每次启动内核时经环境变量交给它，和模型 key 一样；不写进 ip.yaml，也不会被导出。
// 命令和地址只由人在这台电脑上填。I.P. 包里声明的只拿来显示和预选岗位、工具。

import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'l10n/l10n.dart';
import 'storage.dart';
import 'tool_client.dart';

/// 接上的一个 MCP 服务器。[url] 不为空是远程服务，否则是本机程序。
@immutable
class LocalTool {
  const LocalTool({
    required this.id,
    this.url = '',
    this.token = '',
    this.command = '',
    this.args = const [],
    this.env = const {},
    this.roles = const [],
    this.tools = const [],
    this.listed = const [],
  });

  factory LocalTool.fromJson(Json j) => LocalTool(
    id: j['id'] as String,
    url: j['url'] as String? ?? '',
    token: j['token'] as String? ?? '',
    command: j['command'] as String? ?? '',
    args: _strings(j['args']),
    env: (j['env'] as Map? ?? const {}).cast<String, String>(),
    roles: _strings(j['roles']),
    tools: _strings(j['tools']),
    listed: _strings(j['listed']),
  );

  /// 从人填的内容整理出来；填得不对抛 [FormatException]，`message` 是给人看的话。
  ///
  /// [args] 一行一个参数。[env] 里名字和值都空着的那几行不算。
  factory LocalTool.parse({
    required String id,
    required bool remote,
    String url = '',
    String token = '',
    String command = '',
    String args = '',
    List<(String, String)> env = const [],
  }) {
    final name = id.trim();
    // 它要拼进 `mcp__<名字>__<工具>`，和内核的规则一样。
    if (!RegExp(r'^[A-Za-z0-9_-]{1,24}$').hasMatch(name) || name.contains('__')) {
      throw FormatException(tr('名字只能用英文字母、数字、- 和 _，最多 24 个字，不能有连着的两个 _'));
    }
    if (remote) {
      final key = token.trim();
      if (!RegExp(r'^[\x21-\x7e]*$').hasMatch(key)) throw FormatException(tr('访问令牌里有空格或中文，看看是不是多复制了'));
      return LocalTool(id: name, url: _parseUrl(url), token: key);
    }
    final program = command.trim();
    if (program.isEmpty) throw FormatException(tr('请填命令，例如 npx'));
    // 从说明里整行粘过来的（`npx -y 某某`）；带空格的完整路径（`C:\Program Files\…`）不算。
    if (program.contains(RegExp(r'\s')) && !program.contains(RegExp(r'[/\\]'))) {
      throw FormatException(tr('“命令”只写程序名，后面的参数写到“参数”里，一行一个'));
    }
    final vars = <String, String>{};
    for (final (rawName, value) in env) {
      final name = rawName.trim();
      if (name.isEmpty && value.isEmpty) continue;
      if (!RegExp(r'^[A-Za-z_][A-Za-z0-9_]*$').hasMatch(name)) throw FormatException(tr('环境变量的名字只能用英文字母、数字和 _'));
      if (value.isEmpty) throw FormatException(tr('环境变量 {name} 还没填值', {'name': name}));
      if (vars.containsKey(name)) throw FormatException(tr('环境变量 {name} 写了两次', {'name': name}));
      vars[name] = value;
    }
    return LocalTool(
      id: name,
      command: program,
      args: [
        for (final line in args.split('\n'))
          if (line.trim().isNotEmpty) line.trim(),
      ],
      env: vars,
    );
  }

  /// 员工看到的工具名是 `mcp__<id>__<工具>`。
  final String id;
  final String url;
  final String token;
  final String command;
  final List<String> args;
  final Map<String, String> env;

  /// 给哪些岗位用、交出哪些工具，都不能为空。
  final List<String> roles;
  final List<String> tools;

  /// 上次试连时服务器列出的全部工具名：改给谁用时不用再连一次。
  final List<String> listed;

  bool get remote => url.isNotEmpty;

  /// 接法一样：岗位和工具怎么选不算。
  bool sameConnection(LocalTool o) =>
      url == o.url && token == o.token && command == o.command && listEquals(args, o.args) && mapEquals(env, o.env);

  LocalTool grant({required List<String> roles, required List<String> tools, required List<String> listed}) =>
      LocalTool(
        id: id,
        url: url,
        token: token,
        command: command,
        args: args,
        env: env,
        roles: roles,
        tools: tools,
        listed: listed,
      );

  Json toJson() => {
    'id': id,
    if (remote) ...{
      'url': url,
      if (token.isNotEmpty) 'token': token,
    } else ...{
      'command': command,
      'args': args,
      'env': env,
    },
    'roles': roles,
    'tools': tools,
    'listed': listed,
  };

  /// 交给内核的样子（字段名和 `ip.yaml` 的 `mcp_servers` 一样），和里面提到的变量的值。
  (Json, Map<String, String>) forKernel(String prefix) {
    if (remote) {
      return ({'url': url, if (token.isNotEmpty) 'bearer_token_env': prefix}, {if (token.isNotEmpty) prefix: token});
    }
    final names = env.keys.toList();
    return (
      {
        'command': command,
        'args': args,
        'env_from': {for (final (i, name) in names.indexed) name: '${prefix}_$i'},
      },
      {for (final (i, name) in names.indexed) '${prefix}_$i': env[name]!},
    );
  }

  static String _parseUrl(String input) {
    var text = input.trim();
    if (text.isEmpty) throw FormatException(tr('请填地址，例如 https://example.com/mcp'));
    if (!text.contains('://')) text = 'https://$text';
    final uri = Uri.tryParse(text);
    if (uri == null ||
        !const {'http', 'https'}.contains(uri.scheme) ||
        uri.host.isEmpty ||
        uri.userInfo.isNotEmpty ||
        uri.hasFragment) {
      throw FormatException(tr('地址要像 https://example.com/mcp 这样'));
    }
    if (uri.scheme == 'http' && !const {'localhost', '127.0.0.1', '::1'}.contains(uri.host)) {
      throw FormatException(tr('要用 https 地址：http 会明文传令牌和数据，只能用来连这台电脑自己'));
    }
    return text;
  }

  static List<String> _strings(Object? v) => [for (final s in v as List? ?? const []) s as String];
}

/// 换了主机就不沿用以前的令牌：不能把它发给另一台主机。
String keptToken(LocalTool? old, String url) {
  if (old == null || !old.remote) return '';
  try {
    return Uri.parse(LocalTool._parseUrl(url)).origin == Uri.parse(old.url).origin ? old.token : '';
  } on FormatException {
    return '';
  }
}

/// 接上的全部工具，和内核说的情况。
class LocalTools extends ChangeNotifier {
  LocalTools(this._secrets);

  final SecretStore _secrets;

  static const _key = 'local.tools';

  /// 按加的先后。
  List<LocalTool> list = const [];

  /// 以前接的读不出来时给人看的话。
  String? note;

  /// 内核说的：连上没有、哪些岗位还缺什么；还没问到时为 null。
  ToolsView? view;

  bool _loaded = false;

  /// 安全存储用不了、人选了“这次先用”：只放在内存里，关了 App 就没了；绝不改存明文。
  bool _session = false;
  bool _disposed = false;

  LocalTool? operator [](String id) => list.where((t) => t.id == id).firstOrNull;

  /// 启动内核时给它的环境变量。读不出来时不抛错：工具用不了，员工照样能用。
  Future<Map<String, String>> environment() async {
    try {
      await _load();
    } catch (e) {
      note = storageProblem(tr('系统的安全存储读不出来，以前接的工具这次用不了。'), e);
      _changed();
    }
    if (list.isEmpty) return const {};
    final servers = <String, Json>{};
    final secrets = <String, String>{};
    for (final (i, tool) in list.indexed) {
      final (server, values) = tool.forKernel('OPENIP_TOOL_$i');
      servers[tool.id] = {...server, 'roles': tool.roles, 'tools': tool.tools};
      secrets.addAll(values);
    }
    return {'OPENIP_TOOLS': jsonEncode(servers), ...secrets};
  }

  Future<void> _load() async {
    if (_loaded || _session) return;
    final text = await _secrets.read(_key);
    note = null;
    try {
      list = [for (final t in jsonDecode(text ?? '[]') as List) LocalTool.fromJson(t as Json)];
    } catch (_) {
      list = const [];
      note = tr('以前接的工具读不出来了，要重新接一次。');
    }
    _loaded = true;
    _changed();
  }

  /// 加上或换掉同名的。存不进去时抛错，什么都不变；[once] 是人选了“这次先用，不存”。
  Future<void> put(LocalTool tool, {bool once = false}) => _replace(tool.id, tool, once: once);

  Future<void> remove(String id) => _replace(id, null);

  Future<void> _replace(String id, LocalTool? tool, {bool once = false}) async {
    // 启动时没读出来的，先读到再改，不然会把以前存的盖掉。
    if (!once) await _load();
    final had = list.any((t) => t.id == id);
    final next = [
      for (final t in list)
        if (t.id != id) t else ?tool,
      if (!had) ?tool,
    ];
    if (once) {
      _session = true;
    } else if (!_session) {
      final text = jsonEncode([for (final t in next) t.toJson()]);
      await _secrets.write(_key, text);
      if (await _secrets.read(_key) != text) throw StateError(tr('系统的安全存储写不进去'));
    }
    list = next;
    note = null;
    _changed();
  }

  /// 问一次内核。问不到时留着上次的。
  Future<void> refresh(ToolClient client) async {
    try {
      view = await client.view();
      _changed();
    } catch (e) {
      debugPrint('问不到工具的情况：$e');
    }
  }

  /// 内核停了，它说过的不算数了。
  void forgetView() => view = null;

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
