// 导入 I.P. 包的入口（docs/ip/desktop.md 7.2）和还没有数字员工时的空状态（7.1）。
// 引导页第 2 步、空状态的按钮、“设置 → 导入”都用同一块 [ImportPanel]，走到哪一步记在 AppState.packImport。
//
// 包可能来自别人：里面的文字一律当普通文字显示，不当 Markdown，链接写出完整地址。

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../desktop/kernel.dart';
import '../ipctx.dart';
import '../l10n/l10n.dart';
import '../pack_client.dart';
import '../pack_import.dart';
import 'common.dart';
import 'tools_page.dart';

class ImportPanel extends StatelessWidget {
  const ImportPanel({super.key});

  @override
  Widget build(BuildContext context) {
    final flow = AppScope.of(context).packImport;
    return switch (flow.stage) {
      ImportStage.pick => const _Pick(),
      ImportStage.checking => _Busy(tr('正在检查包里的内容…')),
      ImportStage.preview => _Preview(flow),
      ImportStage.writing => _Busy(tr('正在备份和写入，不要关掉 App…')),
      ImportStage.done => _Done(flow),
    };
  }
}

/// 拖文件或选文件。
class _Pick extends StatefulWidget {
  const _Pick();

  @override
  State<_Pick> createState() => _PickState();
}

class _PickState extends State<_Pick> {
  bool _over = false;

  Future<void> _pick() async {
    final state = AppScope.read(context);
    try {
      final file = await state.pickPack();
      if (file != null) await state.packImport.open(file);
    } catch (e) {
      state.packImport.fail(tr('打不开选文件的窗口：{e}', {'e': e}));
    }
  }

  void _dropped(DropDoneDetails d) {
    setState(() => _over = false);
    final flow = AppScope.read(context).packImport;
    if (d.files.length != 1) return flow.fail(tr('一次只能导入一个 I.P. 包'));
    flow.open(d.files.single);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        DropTarget(
          onDragEntered: (_) => setState(() => _over = true),
          onDragExited: (_) => setState(() => _over = false),
          onDragDone: _dropped,
          child: Container(
            key: const ValueKey('import-drop'),
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 28),
            decoration: BoxDecoration(
              color: _over ? scheme.primary.withValues(alpha: 0.10) : scheme.onSurface.withValues(alpha: 0.04),
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: _over ? scheme.primary : theme.hintColor.withValues(alpha: 0.4)),
            ),
            child: Column(
              children: [
                Icon(Icons.inventory_2_outlined, size: 28, color: theme.hintColor),
                const SizedBox(height: 10),
                Text(tr('把 .ipctx 文件拖到这里'), textAlign: TextAlign.center),
                const SizedBox(height: 12),
                OutlinedButton(key: const ValueKey('import-pick'), onPressed: _pick, child: Text(tr('选文件'))),
              ],
            ),
          ),
        ),
        const SizedBox(height: 8),
        const Align(alignment: Alignment.centerLeft, child: PackDownloadLink()),
        if (AppScope.of(context).packImport.error case final error?) _ErrorText(error),
      ],
    );
  }
}

class _ErrorText extends StatelessWidget {
  const _ErrorText(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 8),
    child: Text(
      text,
      key: const ValueKey('import-error'),
      style: TextStyle(color: Theme.of(context).colorScheme.error),
    ),
  );
}

class _Busy extends StatelessWidget {
  const _Busy(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 28),
    child: Column(
      key: const ValueKey('import-busy'),
      children: [
        const SizedBox.square(dimension: 22, child: CircularProgressIndicator(strokeWidth: 2.5)),
        const SizedBox(height: 12),
        Text(text, textAlign: TextAlign.center),
      ],
    ),
  );
}

/// 包里有什么、会改什么，要人选的在这里选。确认以前什么都没写。
class _Preview extends StatelessWidget {
  const _Preview(this.flow);

  final PackImport flow;

  Future<void> _confirm(BuildContext context) async {
    final report = flow.report!;
    final risky = report.unpriced.keys.where((slot) {
      final price = flow.prices[slot];
      return price == null || (price.input == 0 && price.output == 0);
    }).toList();
    if (flow.invalidPrices.isEmpty && risky.isNotEmpty) {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(tr('确认预算风险')),
          content: SingleChildScrollView(
            child: Text(tr('以下模型未定价或价格为零。未定价的岗位不会按预算停止，零价调用不会扣减预算。仅在确认费用后继续。\n{models}', {'models': risky.join('\n')})),
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('返回填价'))),
            FilledButton(
              key: const ValueKey('accept-price-risk'),
              onPressed: () => Navigator.pop(context, true),
              child: Text(tr('确认并导入')),
            ),
          ],
        ),
      );
      if (confirmed != true || !context.mounted || flow.report != report) return;
    }
    await flow.confirm();
  }

  @override
  Widget build(BuildContext context) {
    final r = flow.report!;
    final muted = TextStyle(color: Theme.of(context).hintColor, height: 1.5);
    final asks = r.items.where((i) => i.asks).toList();
    final names = {for (final role in r.roles) role.id: role.name};
    return Column(
      key: const ValueKey('import-preview'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(r.name.isEmpty ? flow.file!.name : r.name, style: const TextStyle(fontWeight: FontWeight.w600)),
        Text(
          [
            tr('{time} 导出', {'time': formatTime(r.exportedMs)}),
            if (r.previousMs case final ms?) tr('这个来源在 {time} 导入过', {'time': formatTime(ms)}),
          ].join(' · '),
          style: muted,
        ),
        const SizedBox(height: 8),
        Text(tr('只导入你信得过的包：里面的岗位说明会指挥数字员工怎么做事。'), style: muted),
        const SizedBox(height: 8),
        _Counts(r),
        _Section(title: tr('岗位说明（{n} 个）', {'n': r.roles.length}), children: [for (final role in r.roles) _Role(role)]),
        if (asks.isNotEmpty) ...[_Heading(tr('这几项和本机的不一样，用哪边的？')), for (final item in asks) _Choice(item, flow)],
        if (r.unpriced.isNotEmpty) ...[
          _Heading(tr('每日预算要知道模型的价格')),
          Text(tr('填每百万 token 的美元价。不填也能导入，但用它的岗位没有每日预算，花多少不会自动停。'), style: muted),
          for (final MapEntry(:key, :value) in r.unpriced.entries)
            _PriceRow(key, [for (final id in value) names[id] ?? id], flow),
        ],
        ..._details(context, r, done: false),
        if (flow.error case final error?) _ErrorText(error),
        const SizedBox(height: 16),
        Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            TextButton(key: const ValueKey('import-cancel'), onPressed: flow.reset, child: Text(tr('取消'))),
            const SizedBox(width: 8),
            Flexible(
              child: FilledButton(
                key: const ValueKey('import-confirm'),
                onPressed: () => _confirm(context),
                child: Text(tr('导入并重启内核')),
              ),
            ),
          ],
        ),
      ],
    );
  }
}

class _Done extends StatelessWidget {
  const _Done(this.flow);

  final PackImport flow;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final r = flow.report!;
    final muted = TextStyle(color: Theme.of(context).hintColor, height: 1.5);
    return Column(
      key: const ValueKey('import-done'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(tr('导入好了'), style: const TextStyle(fontWeight: FontWeight.w600)),
        const SizedBox(height: 4),
        Text(switch (state.kernel?.state) {
          KernelState.running when state.connected => tr('内核已经重启，新的岗位可以用了。'),
          KernelState.failed => tr('东西都写好了，但是内核没能重启，原因在设置的“通用”页。'),
          _ => tr('正在重启内核，重启完就能用…'),
        }),
        const SizedBox(height: 8),
        _Counts(r),
        ..._details(context, r, done: true),
        const SizedBox(height: 8),
        SelectableText(tr('导入以前的数据备份在 {path}', {'path': flow.backup}), style: muted),
        const SizedBox(height: 8),
        Align(
          alignment: Alignment.centerRight,
          child: TextButton(key: const ValueKey('import-again'), onPressed: flow.reset, child: Text(tr('再导入一个'))),
        ),
      ],
    );
  }
}

/// 预览和结果都要写明的：缺的工具、没导入的东西、改过的地方。
List<Widget> _details(BuildContext context, PackReport r, {required bool done}) {
  final ctx = r.context;
  final skipped = [...r.skipped, ...?ctx?.skipped];
  List<Widget> lines(Iterable<String> texts) => [for (final t in texts) _Line(t)];
  return [
    if (ctx != null && ctx.conflicts.isNotEmpty)
      _Section(
        title: tr('团队上下文里两边都改过的 {n} 条，包里的写法做成提议，等你审核', {'n': ctx.conflicts.length}),
        children: lines(ctx.conflicts),
      ),
    if (r.missingTools.isNotEmpty) ...[
      _Heading(tr('还缺 {n} 个外部工具', {'n': r.missingTools.length})),
      Text(tr('没接上时，用到它们的岗位照样能对话，只是做不了那部分活。'), style: TextStyle(color: Theme.of(context).hintColor)),
      for (final tool in r.missingTools) _Tool(tool, done: done),
      if (!done) _Line(tr('导入以后在“设置 → 工具”里接。')),
    ],
    if (skipped.isNotEmpty)
      _Section(
        title: done ? tr('没导入的 {n} 项', {'n': skipped.length}) : tr('会跳过的 {n} 项', {'n': skipped.length}),
        open: true,
        children: lines(skipped.map((s) => tr('{what}：{why}', {'what': s.what, 'why': s.why}))),
      ),
    if (r.notes.isNotEmpty) _Section(title: tr('改过才导入的 {n} 处', {'n': r.notes.length}), children: lines(r.notes)),
    if (r.items.any((i) => i.state == 'gone') || (ctx?.gone.isNotEmpty ?? false))
      _Section(
        title: tr('以前的包里有、这次没有的，本机的留着'),
        children: lines([...r.items.where((i) => i.state == 'gone').map((i) => i.title), ...?ctx?.gone]),
      ),
    if (r.leftOut.isNotEmpty)
      _Section(title: tr('来源那边用了、没放进包里的 {n} 项', {'n': r.leftOut.length}), children: lines(r.leftOut)),
  ];
}

/// 几个岗位、几位员工、多少条团队上下文，和本机比会怎么样。
class _Counts extends StatelessWidget {
  const _Counts(this.report);

  final PackReport report;

  @override
  Widget build(BuildContext context) {
    int items(Set<String> states) => report.items.where((i) => states.contains(i.state)).length;
    final (fresh, updated, kept) = (items({'new'}), items({'update'}), items({'same', 'kept'}));
    final c = report.context;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(tr('{roles} 个岗位、{agents} 位员工', {'roles': report.roles.length, 'agents': report.agents})),
        if (report.items.isNotEmpty && report.previousMs != null)
          Text(tr('岗位、员工和规则：新加 {a}，更新 {b}，不动 {c}', {'a': fresh, 'b': updated, 'c': kept})),
        if (c != null)
          Text(
            tr('团队上下文 {n} 条：新加 {a}，更新 {b}，不动 {c}', {
              'n': c.total,
              'a': c.added.length,
              'b': c.updated.length,
              'c': c.unchanged + c.kept.length,
            }),
          ),
        if (report.schedules > 0) Text(tr('{n} 个定时任务，导入后都停着，要用的自己打开', {'n': report.schedules})),
      ],
    );
  }
}

class _Role extends StatelessWidget {
  const _Role(this.role);

  final PackRole role;

  @override
  Widget build(BuildContext context) {
    final muted = TextStyle(color: Theme.of(context).hintColor, fontSize: 12.5, height: 1.5);
    return ExpansionTile(
      key: ValueKey('import-role-${role.id}'),
      tilePadding: EdgeInsets.zero,
      childrenPadding: const EdgeInsets.only(bottom: 12),
      expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
      shape: const Border(),
      title: Text(role.name),
      subtitle: Text(
        [
          role.uses.isEmpty || role.uses == role.model
              ? role.model
              : tr('包里写的是 {model}，这里用 {uses}', {'model': role.model, 'uses': role.uses}),
          if (role.budget case final b?) tr('每天最多 {n} 美元', {'n': b}),
          if (role.agentsWithTools > 0) tr('{n} 位能用文件和命令行', {'n': role.agentsWithTools}),
        ].join(' · '),
        style: muted,
      ),
      children: [SelectableText(role.description, style: const TextStyle(height: 1.5))],
    );
  }
}

class _Choice extends StatelessWidget {
  const _Choice(this.item, this.flow);

  final PackItem item;
  final PackImport flow;

  @override
  Widget build(BuildContext context) {
    final removed = item.state == 'removed';
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: 12,
        runSpacing: 6,
        children: [
          Text(removed ? tr('{title}（本机删掉了）', {'title': item.title}) : item.title),
          SegmentedButton<bool>(
            key: ValueKey('import-choice-${item.key}'),
            showSelectedIcon: false,
            segments: [
              ButtonSegment(value: false, label: Text(removed ? tr('不加回来') : tr('留本机的'))),
              ButtonSegment(value: true, label: Text(tr('用包里的'))),
            ],
            selected: {flow.take.contains(item.key)},
            onSelectionChanged: (v) => flow.choose(item.key, fromPack: v.first),
          ),
        ],
      ),
    );
  }
}

/// 一个没有价格的模型：两个数都填对了才算填了。
class _PriceRow extends StatefulWidget {
  const _PriceRow(this.model, this.roles, this.flow);

  final String model;
  final List<String> roles;
  final PackImport flow;

  @override
  State<_PriceRow> createState() => _PriceRowState();
}

class _PriceRowState extends State<_PriceRow> {
  late final PackPrice? _before = widget.flow.prices[widget.model];
  late final _input = TextEditingController(text: _before?.input.toString());
  late final _output = TextEditingController(text: _before?.output.toString());

  @override
  void dispose() {
    _input.dispose();
    _output.dispose();
    super.dispose();
  }

  static double? _parse(TextEditingController c) {
    final v = double.tryParse(c.text.trim());
    return v != null && v.isFinite && v >= 0 ? v : null;
  }

  void _changed(String _) {
    final (i, o) = (_parse(_input), _parse(_output));
    final empty = _input.text.trim().isEmpty && _output.text.trim().isEmpty;
    widget.flow.setPrice(widget.model, i == null || o == null ? null : PackPrice(i, o), empty: empty);
    setState(() {});
  }

  Widget _field(String key, String label, TextEditingController c) => Expanded(
    child: TextField(
      key: ValueKey('import-price-$key-${widget.model}'),
      controller: c,
      onChanged: _changed,
      keyboardType: const TextInputType.numberWithOptions(decimal: true),
      decoration: InputDecoration(
        labelText: label,
        isDense: true,
        errorText: c.text.trim().isNotEmpty && _parse(c) == null ? tr('要填数字') : null,
      ),
    ),
  );

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 8),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(tr('{model}（{roles}）', {'model': widget.model, 'roles': widget.roles.join(tr('、'))})),
        const SizedBox(height: 6),
        Row(children: [_field('in', tr('输入'), _input), const SizedBox(width: 12), _field('out', tr('输出'), _output)]),
      ],
    ),
  );
}

class _Tool extends StatelessWidget {
  const _Tool(this.tool, {required this.done});

  final PackTool tool;

  /// 已经导入了：能去接。
  final bool done;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 4),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(tool.purpose.isEmpty ? tool.id : tr('{what}：{why}', {'what': tool.id, 'why': tool.purpose})),
        Text(
          tr('要用它的岗位：{roles}', {'roles': tool.roles.join(tr('、'))}),
          style: TextStyle(color: Theme.of(context).hintColor, fontSize: 12.5),
        ),
        if (tool.homepage case final url?)
          TextButton(
            style: TextButton.styleFrom(padding: EdgeInsets.zero, minimumSize: const Size(0, 28)),
            onPressed: () => openExternal(context, url),
            child: Text(url),
          ),
        // 内核重启完、说得出缺什么以后才能接。
        if (AppScope.of(context).localTools?.view case final view? when done)
          if (view.missing.contains(tool.id))
            OutlinedButton(
              key: ValueKey('import-connect-${tool.id}'),
              onPressed: () => showToolForm(context, id: tool.id),
              child: Text(tr('去接上')),
            )
          else
            Text(tr('已经接上了'), style: TextStyle(color: Theme.of(context).colorScheme.primary)),
      ],
    ),
  );
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 14, bottom: 4),
    child: Text(text, style: const TextStyle(fontWeight: FontWeight.w600)),
  );
}

class _Line extends StatelessWidget {
  const _Line(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 6),
    child: Text(text, style: const TextStyle(height: 1.5)),
  );
}

/// 能展开的一段。
class _Section extends StatelessWidget {
  const _Section({required this.title, required this.children, this.open = false});

  final String title;
  final List<Widget> children;
  final bool open;

  @override
  Widget build(BuildContext context) => ExpansionTile(
    initiallyExpanded: open,
    tilePadding: EdgeInsets.zero,
    childrenPadding: const EdgeInsets.only(left: 12, bottom: 6),
    expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
    shape: const Border(),
    title: Text(title, style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 14)),
    children: children,
  );
}

/// 设置里的“导出 I.P. 包”按钮打开的框：先看包里会有什么，再存成文件。
Future<void> showExportPack(BuildContext context) =>
    showDialog<void>(context: context, builder: (context) => const _ExportDialog());

class _ExportDialog extends StatefulWidget {
  const _ExportDialog();

  @override
  State<_ExportDialog> createState() => _ExportDialogState();
}

class _ExportDialogState extends State<_ExportDialog> {
  final _name = TextEditingController(text: tr('我的团队'));
  PackContents? _what;
  String? _error;
  String? _saved;
  bool _redact = false;
  bool _withoutContext = false;
  bool _busy = true;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _run((c) async => _what = await c.contents()));
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function(PackClient client) work) async {
    if (!mounted) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final client = AppScope.read(context).packClient;
      if (client == null) throw PackError(tr('还没连上主机'));
      await work(client);
    } on PackSecrets catch (e) {
      // 看过以后内容又变了：按新的来，重新问一次。
      _error = [e.message, for (final f in e.findings) f.place].join('\n');
    } catch (e) {
      _error = '$e';
    }
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _export() async {
    final save = AppScope.read(context).savePack;
    final name = _name.text.trim();
    await _run((c) async {
      final bytes = await c.export(name, redact: _redact, contextSnapshot: _what?.contextSnapshot);
      // 文件名里不能有的字符换掉；包里的名字不变。
      _saved = await save('${name.replaceAll(RegExp(r'[\\/:*?"<>|\x00-\x1f]'), '_')}.ipctx', bytes);
    });
  }

  @override
  Widget build(BuildContext context) {
    final what = _what;
    final theme = Theme.of(context);
    final secrets = what?.findings ?? const <PackFinding>[];
    final ready =
        !_busy &&
        what != null &&
        _name.text.trim().isNotEmpty &&
        (secrets.isEmpty || _redact) &&
        (!what.contextMissing || _withoutContext);
    return AlertDialog(
      title: Text(tr('导出 I.P. 包')),
      content: SizedBox(
        width: 440,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(tr('包里有内部的提示词、岗位记忆和团队资料，只发给该看的人。不带对话记录、密钥和工具的启动命令。')),
              const SizedBox(height: 12),
              if (what != null) ...[
                Text(tr('岗位 {n} 个：{names}', {'n': what.roles.length, 'names': what.roles.join(tr('、'))})),
                Text(
                  tr('员工 {a} 位，定时任务 {b} 个，岗位记忆 {c} 份，团队上下文 {d} 条', {
                    'a': what.agents,
                    'b': what.schedules,
                    'c': what.memories,
                    'd': what.context,
                  }),
                ),
                if (what.contextSnapshot != null)
                  Text(tr('包含团队上下文仓库当前已提交的快照和附件，不带 Git 历史或未提交的修改。'), key: const ValueKey('export-snapshot')),
                if (what.contextMissing)
                  CheckboxListTile(
                    key: const ValueKey('export-without-context'),
                    contentPadding: EdgeInsets.zero,
                    controlAffinity: ListTileControlAffinity.leading,
                    value: _withoutContext,
                    onChanged: _busy ? null : (v) => setState(() => _withoutContext = v ?? false),
                    title: Text(tr('确认只导出组织和岗位记忆，不含团队上下文')),
                    subtitle: Text(tr('如需完整包，请管理员配置导出仓库，再用有管理权限的设备连接。')),
                  ),
                for (final n in what.notes) Text(n, style: TextStyle(color: theme.hintColor)),
                if (what.leftOut.isNotEmpty)
                  _Section(
                    title: tr('不会带走的 {n} 项', {'n': what.leftOut.length}),
                    children: [for (final l in what.leftOut) _Line(l)],
                  ),
                if (secrets.isNotEmpty) ...[
                  _Heading(tr('有像密钥的内容')),
                  for (final f in secrets) _Line(tr('{place}：{n} 处', {'place': f.place, 'n': f.count})),
                  CheckboxListTile(
                    key: const ValueKey('export-redact'),
                    contentPadding: EdgeInsets.zero,
                    controlAffinity: ListTileControlAffinity.leading,
                    value: _redact,
                    onChanged: (v) => setState(() => _redact = v ?? false),
                    title: Text(tr('抹掉这些内容再导出（本机的不变）')),
                  ),
                ],
                const SizedBox(height: 12),
                TextField(
                  key: const ValueKey('export-name'),
                  controller: _name,
                  maxLength: 80,
                  onChanged: (_) => setState(() {}),
                  decoration: InputDecoration(labelText: tr('包的名字')),
                ),
              ],
              if (_busy) const LinearProgressIndicator(),
              if (_error case final error?)
                Text(
                  error,
                  key: const ValueKey('export-error'),
                  style: TextStyle(color: theme.colorScheme.error),
                ),
              if (_saved case final path?)
                SelectableText(tr('存到了 {path}', {'path': path}), key: const ValueKey('export-saved')),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('关闭'))),
        FilledButton(key: const ValueKey('export-save'), onPressed: ready ? _export : null, child: Text(tr('导出…'))),
      ],
    );
  }
}

class PackDownloadLink extends StatelessWidget {
  const PackDownloadLink({super.key});

  @override
  Widget build(BuildContext context) =>
      TextButton(onPressed: () => openExternal(context, packDownloads), child: Text(tr('去哪下载 I.P. 包')));
}

/// 空状态的主按钮打开的框。
Future<void> showImportPack(BuildContext context) => showDialog<void>(
  context: context,
  builder: (context) => AlertDialog(
    title: Text(tr('导入 I.P. 包')),
    content: const SizedBox(width: 480, child: SingleChildScrollView(child: ImportPanel())),
    actions: [TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('关闭')))],
  ),
);

/// 本机模式还没有数字员工时，代替各页的内容（desktop.md 7.1）：每一页都指得到导入。
class NoStaffHint extends StatelessWidget {
  const NoStaffHint({super.key, required this.detail, this.onCreate, this.shrink = false});

  /// 这一页在有了员工以后会有什么。
  final String detail;

  /// 给了时多一个次要入口“自己新建岗位”。
  final VoidCallback? onCreate;

  /// 只占内容那么大（首页的卡片）；默认占满一页、放在正中。
  final bool shrink;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      widthFactor: shrink ? 1 : null,
      heightFactor: shrink ? 1 : null,
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 380),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(tr('还没有数字员工'), style: theme.textTheme.titleMedium, textAlign: TextAlign.center),
              const SizedBox(height: 6),
              Text(
                detail,
                textAlign: TextAlign.center,
                style: TextStyle(color: theme.colorScheme.onSurfaceVariant, height: 1.5),
              ),
              const SizedBox(height: 16),
              FilledButton(
                key: const ValueKey('import-pack'),
                onPressed: () => showImportPack(context),
                child: Text(tr('导入 I.P. 包')),
              ),
              const SizedBox(height: 4),
              const PackDownloadLink(),
              if (onCreate != null)
                TextButton(key: const ValueKey('create-first-role'), onPressed: onCreate, child: Text(tr('自己新建岗位'))),
            ],
          ),
        ),
      ),
    );
  }
}
