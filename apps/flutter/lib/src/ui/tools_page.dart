// “设置 → 工具”（docs/ip/desktop.md 7.3）：岗位还缺哪些外部工具，用户自己接上 MCP 服务器，决定给谁用。
//
// 包里写的用途、链接照原样当普通文字显示，标明来自哪个包；命令和地址一律由人填，不从包里带。

import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:flutter/material.dart';

import '../app_state.dart';
import '../host_http.dart';
import '../l10n/l10n.dart';
import '../local_tools.dart';
import '../storage.dart';
import '../tool_client.dart';
import 'common.dart';
import 'shell/settings.dart';

/// 岗位、员工页上的一行“缺工具：…”，点了去“工具”页。不缺时什么都不占。
class MissingToolsHint extends StatelessWidget {
  const MissingToolsHint(this.roleId, {super.key});

  final String roleId;

  @override
  Widget build(BuildContext context) {
    final missing = AppScope.of(context).missingTools(roleId);
    if (missing.isEmpty) return const SizedBox.shrink();
    return Align(
      alignment: Alignment.centerLeft,
      child: TextButton.icon(
        key: ValueKey('missing-tools-$roleId'),
        style: TextButton.styleFrom(padding: const EdgeInsets.symmetric(horizontal: 4), minimumSize: const Size(0, 32)),
        onPressed: () => showSettings(context, tab: SettingsTab.tools),
        icon: const Icon(Icons.extension_outlined, size: 16),
        label: Text(tr('缺工具：{names}', {'names': missing.join(tr('、'))})),
      ),
    );
  }
}

String _roleNames(AppState state, Iterable<String> ids) =>
    ids.map((id) => state.roles.where((r) => r.id == id).firstOrNull?.displayName ?? id).join(tr('、'));

class ToolsPage extends StatefulWidget {
  const ToolsPage({super.key});

  @override
  State<ToolsPage> createState() => _ToolsPageState();
}

class _ToolsPageState extends State<ToolsPage> {
  late final Timer _timer;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _refresh());
    // 刚接上的要等一会儿才知道连没连上。
    _timer = Timer.periodic(const Duration(seconds: 2), (_) {
      if (AppScope.read(context).localTools?.view?.settling ?? false) _refresh();
    });
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  void _refresh() {
    if (mounted) unawaited(AppScope.read(context).refreshTools());
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final tools = state.localMode ? state.localTools : null;
    if (tools == null) {
      if (state.hostManagementClient case final client?) {
        return _HostTools(key: ObjectKey(state.host), client: client);
      }
      return Center(child: Text(state.node != null ? tr('请直连主机查看它的工具和价格。') : tr('尚未连接')));
    }
    final view = tools.view;
    final muted = TextStyle(color: Theme.of(context).hintColor, height: 1.5);
    final written = [...?view?.servers.where((s) => !s.fromApp)];
    final missing = view?.missing ?? const <String>[];
    return ListView(
      children: [
        if (tools.note case final note?)
          Padding(
            padding: const EdgeInsets.fromLTRB(28, 8, 28, 0),
            child: SelectableText(note, style: TextStyle(color: Theme.of(context).colorScheme.error)),
          ),
        if (missing.isNotEmpty)
          SettingsGroup(
            title: tr('岗位还缺的工具'),
            children: [
              Text(tr('这些是导入的 I.P. 包说要用的，工具要你自己找来接上。没接上时，岗位照样能对话，只是做不了那部分活。'), style: muted),
              for (final id in missing) _MissingTool(id),
            ],
          ),
        SettingsGroup(
          title: tr('接上的工具'),
          children: [
            if (tools.list.isEmpty && written.isEmpty) Text(tr('还没有接工具。'), style: muted),
            for (final t in tools.list) _Connected(t),
            for (final s in written)
              _ServerRow(id: s.id, lines: [_grants(state, s.roles, s.tools), tr('写在 ip.yaml 里，要改就改那个文件')], server: s),
            const SizedBox(height: 8),
            Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton.icon(
                key: const ValueKey('add-tool'),
                onPressed: () => showToolForm(context),
                icon: const Icon(Icons.add, size: 18),
                label: Text(tr('接一个工具')),
              ),
            ),
            const SizedBox(height: 12),
            Text(tr('能接的是 MCP 服务器：网上的服务，或者这台电脑上的程序。接法只存在这台电脑的系统安全存储里，导出 I.P. 包时不带。'), style: muted),
          ],
        ),
      ],
    );
  }
}

class _HostTools extends StatefulWidget {
  const _HostTools({super.key, required this.client});

  final ToolClient client;

  @override
  State<_HostTools> createState() => _HostToolsState();
}

class _HostToolsState extends State<_HostTools> {
  late Future<ToolsView> _view = widget.client.view();

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    return ListView(
      children: [
        SettingsGroup(
          title: tr('接上的工具'),
          children: [
            Text(tr('这里显示直连主机的 MCP 状态和授权。连接配置由主机的 ip.yaml 管理。')),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const ValueKey('refresh-host-tools'),
                onPressed: () => setState(() => _view = widget.client.view()),
                child: Text(tr('刷新')),
              ),
            ),
            FutureBuilder<ToolsView>(
              future: _view,
              builder: (context, snap) {
                if (snap.connectionState != ConnectionState.done) return const LinearProgressIndicator();
                if (!snap.hasData) return Text(tr('读取主机工具失败，请刷新或更新主机。'));
                final servers = snap.requireData.servers;
                if (servers.isEmpty) return Text(tr('还没有接工具。'));
                return Column(
                  children: [
                    for (final s in servers)
                      _ServerRow(
                        id: s.id,
                        lines: [_grants(state, s.roles, s.tools), if (s.tools.isNotEmpty) s.tools.join(' · ')],
                        server: s,
                      ),
                  ],
                );
              },
            ),
          ],
        ),
      ],
    );
  }
}

String _grants(AppState state, List<String> roles, List<String> tools) => tr('给 {roles} 用 · {tools}', {
  'roles': roles.isEmpty ? tr('所有岗位') : _roleNames(state, roles),
  'tools': tools.isEmpty ? tr('全部工具') : tr('{n} 个工具', {'n': tools.length}),
});

/// 包里要的一个工具：谁要、要什么、说明在哪。
class _MissingTool extends StatelessWidget {
  const _MissingTool(this.id);

  final String id;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final view = state.localTools!.view!;
    final gaps = <String, Set<String>>{};
    for (final n in view.needsOf(id)) {
      n.gaps.forEach((role, tools) => (gaps[role] ??= {}).addAll(tools));
    }
    final names = {for (final t in gaps.values) ...t};
    final server = view.server(id);
    return Padding(
      key: ValueKey('missing-$id'),
      padding: const EdgeInsets.symmetric(vertical: 10),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(id, style: const TextStyle(fontWeight: FontWeight.w600)),
                for (final n in view.needsOf(id)) PackSays(n),
                Text(tr('要用它的岗位：{roles}', {'roles': _roleNames(state, gaps.keys)}), style: _small(context)),
                if (names.isNotEmpty)
                  Text(
                    server == null
                        ? tr('要的工具：{tools}', {'tools': names.join(tr('、'))})
                        : tr('已经接上了，但没给它们：{tools}', {'tools': names.join(tr('、'))}),
                    style: _small(context),
                  ),
                if (server != null && !server.fromApp) Text(tr('写在 ip.yaml 里，要改就改那个文件'), style: _small(context)),
              ],
            ),
          ),
          const SizedBox(width: 12),
          if (server == null || server.fromApp)
            FilledButton(
              key: ValueKey('connect-$id'),
              onPressed: () => showToolForm(context, id: id),
              child: Text(server == null ? tr('去接上') : tr('给它们用')),
            ),
        ],
      ),
    );
  }
}

TextStyle _small(BuildContext context) => TextStyle(color: Theme.of(context).hintColor, fontSize: 12.5, height: 1.5);

/// 包里写的用途和链接。标明是包里说的，不是我们推荐的；链接写出完整地址。
class PackSays extends StatelessWidget {
  const PackSays(this.need, {super.key});

  final ToolNeed need;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        tr('来自 I.P. 包“{pack}”：{what}', {'pack': need.pack, 'what': need.purpose.isEmpty ? tr('没写用途') : need.purpose}),
        style: const TextStyle(height: 1.5),
      ),
      if (need.homepage case final url?)
        TextButton(
          style: TextButton.styleFrom(padding: EdgeInsets.zero, minimumSize: const Size(0, 28)),
          onPressed: () => openExternal(context, url),
          child: Text(url),
        ),
    ],
  );
}

/// 用户接上的一个：连上没有、给谁用，能改、能删。
class _Connected extends StatelessWidget {
  const _Connected(this.tool);

  final LocalTool tool;

  Future<void> _remove(BuildContext context) async {
    final state = AppScope.read(context);
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(tr('删掉工具 {id}？', {'id': tool.id})),
        content: Text(tr('接法和填过的令牌一起删掉，用它的岗位就用不了了。内核会重启，等员工做完手上这一轮，最多 60 秒。')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(tr('取消'))),
          FilledButton(
            key: const ValueKey('remove-tool-confirm'),
            onPressed: () => Navigator.pop(context, true),
            child: Text(tr('删掉并重启内核')),
          ),
        ],
      ),
    );
    if (ok != true) return;
    try {
      await state.removeTool(tool.id);
    } catch (e) {
      if (context.mounted) showError(context, storageProblem(tr('系统的安全存储用不了，没有删掉。'), e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    // 地址里可能带着 key，只写到主机名和端口。
    final where = tool.remote ? Uri.parse(tool.url).authority : [tool.command, ...tool.args].join(' ');
    return _ServerRow(
      id: tool.id,
      lines: [where, _grants(state, tool.roles, tool.tools)],
      server: state.localTools!.view?.server(tool.id),
      actions: [
        IconButton(
          key: ValueKey('edit-tool-${tool.id}'),
          tooltip: tr('编辑'),
          onPressed: () => showToolForm(context, tool: tool),
          icon: const Icon(Icons.edit_outlined, size: 18),
        ),
        IconButton(
          key: ValueKey('remove-tool-${tool.id}'),
          tooltip: tr('删掉'),
          onPressed: () => _remove(context),
          icon: const Icon(Icons.delete_outline, size: 18),
        ),
      ],
    );
  }
}

class _ServerRow extends StatelessWidget {
  const _ServerRow({required this.id, required this.lines, required this.server, this.actions = const []});

  final String id;
  final List<String> lines;

  /// 内核说的；内核没在运行、还没问到时为 null。
  final ToolServer? server;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final (label, color) = switch (server?.state) {
      ToolState.connected => (tr('连上了'), const Color(0xFF22C55E)),
      ToolState.connecting => (tr('正在连…'), Theme.of(context).hintColor),
      ToolState.retrying => (tr('没连上，过一会儿再试'), scheme.error),
      ToolState.failed => (tr('没连上'), scheme.error),
      null => (tr('等内核启动'), Theme.of(context).hintColor),
    };
    return Padding(
      key: ValueKey('tool-$id'),
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: id,
                        style: const TextStyle(fontWeight: FontWeight.w600),
                      ),
                      TextSpan(
                        text: '  $label',
                        style: TextStyle(color: color, fontSize: 12.5),
                      ),
                    ],
                  ),
                ),
                for (final line in lines)
                  Text(line, maxLines: 2, overflow: TextOverflow.ellipsis, style: _small(context)),
                if (server?.error case final error? when error.isNotEmpty)
                  SelectableText(
                    error,
                    minLines: 1,
                    maxLines: 6,
                    style: TextStyle(color: scheme.error, fontSize: 12.5),
                  ),
              ],
            ),
          ),
          ...actions,
        ],
      ),
    );
  }
}

/// 接一个工具，或者改 [tool]。[id] 是包里要的那个名字：接过了就改它，并把包要的岗位和工具选上。
Future<void> showToolForm(BuildContext context, {LocalTool? tool, String? id}) {
  final tools = AppScope.read(context).localTools!;
  return showDialog<void>(
    context: context,
    // 填到一半点到外面不能白填。
    barrierDismissible: false,
    builder: (context) => ToolForm(initial: tool ?? (id == null ? null : tools[id]), id: id),
  );
}

class ToolForm extends StatefulWidget {
  const ToolForm({super.key, this.initial, this.id});

  final LocalTool? initial;
  final String? id;

  @override
  State<ToolForm> createState() => _ToolFormState();
}

/// 一个环境变量：值不显示；[kept] 是以前存的，不改就留空。
class _EnvRow {
  _EnvRow([String name = '', this.kept = '']) : name = TextEditingController(text: name);

  final TextEditingController name;
  final value = TextEditingController();
  final String kept;

  void dispose() {
    name.dispose();
    value.dispose();
  }
}

class _ToolFormState extends State<ToolForm> {
  late final LocalTool? _old = widget.initial;
  late final _id = TextEditingController(text: _old?.id ?? widget.id);
  late final _url = TextEditingController(text: _old?.url);
  late final _command = TextEditingController(text: _old?.command);
  late final _args = TextEditingController(text: _old?.args.join('\n'));
  final _token = TextEditingController();
  late final List<_EnvRow> _env = [
    for (final MapEntry(:key, :value) in (_old?.env ?? const <String, String>{}).entries) _EnvRow(key, value),
  ];
  late bool _remote = _old?.remote ?? true;

  /// 知道本机程序是以自己的身份跑的。换了要跑什么就要再确认一次。
  late bool _trusted = _old != null && !_old.remote;

  /// 试过、连上了的那一份，和它列出的工具；改了接法就不算数。
  late LocalTool? _tested = _old;
  late List<ListedTool> _listed = [
    for (final name in _old?.listed ?? const <String>[]) ListedTool.fromJson({'name': name}),
  ];
  final _roles = <String>{};
  final _tools = <String>{};

  /// 正在试连时，完成它就停下。
  Completer<void>? _testing;
  bool _saving = false;
  String? _error;

  /// 安全存储用不了，等人决定要不要只在这次用。
  bool _unsaved = false;

  late final AppState _state = AppScope.read(context);

  /// 试连的结果：一屏放不下时滚到它，不然原因、要选的岗位都在下面看不见。
  final _result = GlobalKey();

  void _showResult() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (_result.currentContext case final c? when c.mounted) {
      unawaited(
        Scrollable.ensureVisible(c, alignment: _error == null ? 0 : 1, duration: const Duration(milliseconds: 200)),
      );
    }
  });

  List<ToolNeed> get _needs => _state.localTools!.view?.needsOf(_id.text.trim()) ?? const [];

  bool get _busy => _testing != null || _saving;

  @override
  void initState() {
    super.initState();
    _roles.addAll(_old?.roles ?? const []);
    _tools.addAll(_old?.tools ?? const []);
  }

  bool _prefilled = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_prefilled) return;
    _prefilled = true;
    // 从“给它们用”点进来的：把包要的加上，人看过再存。
    if (_old != null && widget.id != null) {
      final names = {for (final t in _listed) t.name};
      for (final n in _needs) {
        _roles.addAll(n.roles);
        _tools.addAll(n.tools.where(names.contains));
      }
    }
  }

  @override
  void dispose() {
    // 关掉这一页就别再连了。
    if (_testing case final t? when !t.isCompleted) t.complete();
    for (final c in [_id, _url, _command, _args, _token]) {
      c.dispose();
    }
    for (final e in _env) {
      e.dispose();
    }
    super.dispose();
  }

  void _changed() => setState(() {
    _error = null;
    _unsaved = false;
  });

  /// 要跑的程序变了。
  void _programChanged() {
    _trusted = false;
    _changed();
  }

  /// 现在填的；填得不对时说明原因，回 null。
  LocalTool? _read({bool quiet = false}) {
    try {
      final tool = LocalTool.parse(
        id: _id.text,
        remote: _remote,
        url: _url.text,
        token: _token.text.trim().isEmpty ? keptToken(_old, _url.text) : _token.text,
        command: _command.text,
        args: _args.text,
        env: [
          for (final e in _env)
            (e.name.text, e.value.text.isEmpty && e.name.text.trim().isNotEmpty ? e.kept : e.value.text),
        ],
      );
      final tools = _state.localTools!;
      if (_old == null && (tools[tool.id] != null || (tools.view?.server(tool.id) != null))) {
        throw FormatException(tr('已经有一个叫 {id} 的工具了', {'id': tool.id}));
      }
      return tool;
    } on FormatException catch (e) {
      if (!quiet) {
        setState(() => _error = e.message);
        _showResult();
      }
      return null;
    }
  }

  Future<void> _test() async {
    _changed();
    final tool = _read();
    if (tool == null) return;
    if (!tool.remote && !_trusted) {
      setState(() => _error = tr('试连会真的运行这个程序，先勾上面那一条'));
      _showResult();
      return;
    }
    final client = _state.toolClient;
    if (client == null) {
      setState(() => _error = tr('内核没在运行，等它启动好再试'));
      _showResult();
      return;
    }
    final stop = _testing = Completer<void>();
    setState(() {});
    List<ListedTool>? listed;
    String? error;
    try {
      listed = await client.test(tool, cancel: stop.future);
      if (listed.isEmpty) error = tr('连上了，但它一个工具都没有');
    } on HostHttpError catch (e) {
      error = e.message;
    } catch (e) {
      error = '$e';
    }
    if (!mounted) return;
    setState(() {
      _testing = null;
      if (stop.isCompleted) return;
      _error = error;
      if (error != null || listed == null) return;
      _tested = tool;
      _listed = listed;
      _select();
    });
    _showResult();
  }

  /// 试连以后预选：以前选过的留着；没有时照包里声明的；包里也没说就全选，岗位由人选。
  void _select() {
    final names = {for (final t in _listed) t.name};
    _tools.retainAll(names);
    final needs = _needs;
    if (_tools.isEmpty) _tools.addAll(needs.expand((n) => n.tools).where(names.contains));
    if (_tools.isEmpty && needs.every((n) => n.tools.isEmpty)) _tools.addAll(names);
    if (_roles.isEmpty) _roles.addAll(needs.expand((n) => n.roles));
  }

  Future<void> _save({bool once = false}) async {
    final tested = _tested;
    if (tested == null) return;
    setState(() {
      _saving = true;
      _error = null;
    });
    // 岗位、工具按页面上列的次序存；岗位删掉了的不带。
    final tool = tested.grant(
      roles: [
        for (final r in _state.roles)
          if (_roles.contains(r.id)) r.id,
      ],
      tools: [
        for (final t in _listed)
          if (_tools.contains(t.name)) t.name,
      ],
      listed: [for (final t in _listed) t.name],
    );
    try {
      await _state.saveTool(tool, once: once);
      if (mounted) Navigator.pop(context);
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _unsaved = true;
        _error = storageProblem(tr('系统的安全存储用不了，没有存。'), e);
      });
      _showResult();
    }
  }

  @override
  Widget build(BuildContext context) {
    AppScope.of(context);
    final now = _read(quiet: true);
    // 没改过接法，或者改了又试连成了：可以选给谁用、可以存。
    final passed = now != null && _tested != null && now.id == _tested!.id && now.sameConnection(_tested!);
    final roles = {for (final r in _state.roles) r.id}.intersection(_roles);
    final changed =
        _old == null ||
        !(_tested?.sameConnection(_old) ?? false) ||
        !setEquals(roles, _old.roles.toSet()) ||
        !setEquals(_tools, _old.tools.toSet());
    final muted = _small(context);
    final error = _error;
    return AlertDialog(
      title: Text(_old == null ? tr('接一个工具') : tr('改工具 {id}', {'id': _old.id})),
      content: SizedBox(
        width: 540,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final n in _needs) ...[PackSays(n), const SizedBox(height: 8)],
              if (_old == null) ...[
                _field(
                  'id',
                  _id,
                  tr('名字'),
                  // 包里的岗位说明按这个名字找工具，不能改。
                  enabled: widget.id == null,
                  helper: widget.id == null ? tr('英文字母、数字，例如 notes。岗位说明里会用到它') : tr('岗位说明里用的就是这个名字'),
                ),
                const SizedBox(height: 12),
              ],
              SegmentedButton<bool>(
                showSelectedIcon: false,
                segments: [
                  ButtonSegment(value: true, label: Text(tr('网上的服务'), key: const ValueKey('tool-remote'))),
                  ButtonSegment(value: false, label: Text(tr('这台电脑上的程序'), key: const ValueKey('tool-local'))),
                ],
                selected: {_remote},
                onSelectionChanged: _busy
                    ? null
                    : (v) {
                        _remote = v.first;
                        _changed();
                      },
              ),
              const SizedBox(height: 12),
              ..._remote ? _remoteFields() : _localFields(),
              const SizedBox(height: 12),
              Column(
                key: _result,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      OutlinedButton(
                        key: const ValueKey('tool-test'),
                        onPressed: _busy ? null : _test,
                        child: Text(tr('试连')),
                      ),
                      const SizedBox(width: 12),
                      if (_testing case final testing?) ...[
                        const SizedBox.square(dimension: 18, child: CircularProgressIndicator(strokeWidth: 2)),
                        const SizedBox(width: 10),
                        Expanded(child: Text(tr('正在连，第一次运行可能要先下载，最多等几分钟'), style: muted)),
                        TextButton(
                          key: const ValueKey('tool-test-stop'),
                          onPressed: testing.isCompleted ? null : () => setState(testing.complete),
                          child: Text(tr('停下')),
                        ),
                      ] else if (passed)
                        Expanded(
                          child: Text(
                            tr('连上过，它有 {n} 个工具', {'n': _listed.length}),
                            key: const ValueKey('tool-ok'),
                            style: TextStyle(color: Theme.of(context).colorScheme.primary),
                          ),
                        )
                      else
                        Expanded(child: Text(tr('连上以后才能选给谁用'), style: muted)),
                    ],
                  ),
                  if (error != null) ...[
                    const SizedBox(height: 8),
                    SelectableText(
                      error,
                      key: const ValueKey('tool-error'),
                      style: TextStyle(color: Theme.of(context).colorScheme.error),
                    ),
                  ],
                  if (_unsaved)
                    Align(
                      alignment: Alignment.centerLeft,
                      child: TextButton(
                        key: const ValueKey('tool-once'),
                        onPressed: _busy ? null : () => _save(once: true),
                        child: Text(tr('这次先用，不存；下次打开再填')),
                      ),
                    ),
                ],
              ),
              if (passed) ..._grantFields(),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(onPressed: _saving ? null : () => Navigator.pop(context), child: Text(tr('取消'))),
        FilledButton(
          key: const ValueKey('tool-save'),
          onPressed: !_busy && passed && changed && roles.isNotEmpty && _tools.isNotEmpty ? _save : null,
          child: Text(tr('保存并重启内核')),
        ),
      ],
    );
  }

  Widget _field(
    String key,
    TextEditingController c,
    String label, {
    String? hint,
    String? helper,
    bool enabled = true,
    bool secret = false,
    int lines = 1,
    VoidCallback? onChanged,
  }) => TextField(
    key: ValueKey('tool-$key'),
    controller: c,
    enabled: enabled && !_busy,
    obscureText: secret,
    autocorrect: false,
    enableSuggestions: false,
    minLines: lines,
    maxLines: lines == 1 ? 1 : 6,
    decoration: InputDecoration(
      labelText: label,
      hintText: hint,
      helperText: helper,
      helperMaxLines: 2,
      border: const OutlineInputBorder(),
    ),
    onChanged: (_) => (onChanged ?? _changed)(),
  );

  List<Widget> _remoteFields() => [
    _field('url', _url, tr('地址'), hint: 'https://example.com/mcp'),
    const SizedBox(height: 12),
    _field(
      'token',
      _token,
      tr('访问令牌（没有就不填）'),
      secret: true,
      helper: keptToken(_old, _url.text).isEmpty ? tr('存在系统的安全存储里，只发给这个地址') : tr('已经存过，不改就留空'),
    ),
  ];

  List<Widget> _localFields() => [
    _field(
      'command',
      _command,
      tr('命令'),
      hint: 'npx',
      helper: tr('程序名或完整路径。Node.js、Python 这些要自己先装好'),
      onChanged: _programChanged,
    ),
    const SizedBox(height: 12),
    _field('args', _args, tr('参数（一行一个）'), hint: '-y\nsome-mcp-server', lines: 2, onChanged: _programChanged),
    const SizedBox(height: 12),
    for (final (i, e) in _env.indexed) ...[
      Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(child: _field('env-name-$i', e.name, tr('环境变量'), hint: 'API_KEY')),
          const SizedBox(width: 8),
          Expanded(
            child: _field(
              'env-value-$i',
              e.value,
              tr('值'),
              secret: true,
              helper: e.kept.isEmpty ? null : tr('已经存过，不改就留空'),
            ),
          ),
          IconButton(
            tooltip: tr('去掉'),
            onPressed: _busy
                ? null
                : () {
                    _env.remove(e);
                    _changed();
                    // 输入框还在这一帧里，等它拆掉再释放。
                    WidgetsBinding.instance.addPostFrameCallback((_) => e.dispose());
                  },
            icon: const Icon(Icons.close, size: 18),
          ),
        ],
      ),
      const SizedBox(height: 8),
    ],
    Align(
      alignment: Alignment.centerLeft,
      child: TextButton.icon(
        key: const ValueKey('tool-add-env'),
        onPressed: _busy
            ? null
            : () {
                _env.add(_EnvRow());
                _changed();
              },
        icon: const Icon(Icons.add, size: 18),
        label: Text(tr('加一个环境变量（key 填在这里，不要写进参数）')),
      ),
    ),
    CheckboxListTile(
      key: const ValueKey('tool-trust'),
      contentPadding: EdgeInsets.zero,
      controlAffinity: ListTileControlAffinity.leading,
      value: _trusted,
      onChanged: _busy ? null : (v) => setState(() => _trusted = v ?? false),
      title: Text(tr('我信得过这个程序。它以我自己的身份运行，不在隔离里：能读写我的文件，也能上网')),
    ),
  ];

  /// 给哪些岗位、交出哪些工具。
  List<Widget> _grantFields() {
    final names = {for (final t in _listed) t.name};
    final absent = {for (final n in _needs) ...n.tools}.difference(names);
    Widget chips(List<Widget> children) => Wrap(spacing: 8, runSpacing: 8, children: children);
    return [
      const Divider(height: 32),
      Text(tr('给哪些岗位用'), style: const TextStyle(fontWeight: FontWeight.w600)),
      const SizedBox(height: 8),
      if (_state.roles.isEmpty) Text(tr('还没有岗位，先导入一个 I.P. 包或新建岗位'), style: _small(context)),
      chips([
        for (final r in _state.roles)
          FilterChip(
            key: ValueKey('tool-role-${r.id}'),
            label: Text(r.displayName),
            selected: _roles.contains(r.id),
            onSelected: _busy ? null : (on) => setState(() => on ? _roles.add(r.id) : _roles.remove(r.id)),
          ),
      ]),
      const SizedBox(height: 16),
      Row(
        children: [
          Expanded(
            child: Text(tr('让他们用哪些工具'), style: const TextStyle(fontWeight: FontWeight.w600)),
          ),
          TextButton(
            key: const ValueKey('tool-all'),
            onPressed: _busy
                ? null
                : () => setState(() => _tools.length == names.length ? _tools.clear() : _tools.addAll(names)),
            child: Text(_tools.length == names.length ? tr('全不选') : tr('全选')),
          ),
        ],
      ),
      if (absent.isNotEmpty) ...[
        Text(
          tr('包里要的 {tools}，这个工具里没有。看看是不是接错了，或者版本不对。', {'tools': absent.join(tr('、'))}),
          key: const ValueKey('tool-absent'),
          style: TextStyle(color: Theme.of(context).colorScheme.error),
        ),
        const SizedBox(height: 8),
      ],
      chips([
        for (final t in _listed)
          FilterChip(
            key: ValueKey('tool-pick-${t.name}'),
            label: Text(t.name),
            tooltip: t.description.isEmpty ? null : t.description,
            selected: _tools.contains(t.name),
            onSelected: _busy ? null : (on) => setState(() => on ? _tools.add(t.name) : _tools.remove(t.name)),
          ),
      ]),
    ];
  }
}
