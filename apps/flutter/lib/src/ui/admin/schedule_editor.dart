// 新建、编辑、删除一条定时任务（m2-spec D-46，backlog F-23 ⑧，“管理”权限）。
// 改动存在主机的数据库里，不写回 ip.yaml；校验和 ip.yaml 一样，主机拒了框不关，显示原因。

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import '../../protocol/client.dart' show IpRequests, RequestError;
import '../../protocol/models.dart';
import '../common.dart';

/// 新建（[existing] 为空）或编辑一条定时任务。保存或删除成功时返回主机回的整张表，取消时返回 null。
Future<List<Schedule>?> showScheduleEditor(BuildContext context, {Schedule? existing}) => showDialog<List<Schedule>>(
  context: context,
  builder: (_) => _ScheduleEditor(existing: existing),
);

/// 发给谁：按路由规则（[_auto]），或某个岗位（可指定员工）。
const _auto = '';

class _ScheduleEditor extends StatefulWidget {
  const _ScheduleEditor({this.existing});

  final Schedule? existing;

  @override
  State<_ScheduleEditor> createState() => _ScheduleEditorState();
}

class _ScheduleEditorState extends State<_ScheduleEditor> {
  late final _id = TextEditingController(text: widget.existing?.id ?? '');
  late final _description = TextEditingController(text: widget.existing?.description ?? '');
  late final _cron = TextEditingController(text: widget.existing?.cron ?? '0 9 * * 1-5');
  late final _offset = TextEditingController(text: widget.existing?.utcOffset ?? '+08:00');
  late final _text = TextEditingController(text: widget.existing?.text ?? '');
  late String _role = widget.existing?.to?.role ?? _auto;

  /// 空字符串是“岗位里当前最空闲的”。
  late String _agent = widget.existing?.to?.agent ?? '';
  late bool _escalate = widget.existing?.to?.escalate ?? false;
  late bool _enabled = widget.existing?.enabled ?? true;
  bool _saving = false;
  String? _error;

  bool get _isNew => widget.existing == null;

  @override
  void dispose() {
    for (final c in [_id, _description, _cron, _offset, _text]) {
      c.dispose();
    }
    super.dispose();
  }

  Future<void> _run(Future<List<Schedule>> Function() work) async {
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final list = await work();
      if (mounted) Navigator.pop(context, list);
    } on RequestError catch (e) {
      if (mounted) setState(() => _error = tr('主机没有保存：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _save() async {
    final id = _id.text.trim();
    if (id.isEmpty || _cron.text.trim().isEmpty || _text.text.trim().isEmpty) {
      setState(() => _error = tr('id、cron 和消息都要写'));
      return;
    }
    final schedule = Schedule(
      id: id,
      description: _description.text.trim(),
      cron: _cron.text.trim(),
      utcOffset: _offset.text.trim().isEmpty ? '+00:00' : _offset.text.trim(),
      to: _role == _auto
          ? null
          : ScheduleTarget(role: _role, agent: _agent.isEmpty ? null : _agent, escalate: _escalate),
      text: _text.text.trim(),
      enabled: _enabled,
      // 编辑器不改重试次数：原样带回，免得保存一次就把 ip.yaml 里写的次数改回默认。
      retries: widget.existing?.retries,
    );
    final client = AppScope.read(context).client;
    await _run(() => client.saveSchedule(schedule));
  }

  Future<void> _delete() async {
    final s = widget.existing!;
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(tr('删掉定时任务「{name}」？', {'name': s.description.isEmpty ? s.id : s.description})),
        content: Text(tr('之后不会再按它发消息；已经发出的对话和上次运行的记录留着。')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(tr('取消'))),
          FilledButton(
            key: const ValueKey('confirm-delete-schedule'),
            onPressed: () => Navigator.pop(context, true),
            child: Text(tr('删掉')),
          ),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    final client = AppScope.read(context).client;
    await _run(() => client.deleteSchedule(s.id));
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    InputDecoration field(String label, {String? hint}) =>
        InputDecoration(labelText: label, hintText: hint, border: const OutlineInputBorder(), isDense: true);
    final staff = state.agents.where((a) => a.role == _role).toList();
    return AlertDialog(
      title: Text(_isNew ? tr('新建定时任务') : tr('编辑定时任务 {id}', {'id': widget.existing!.id})),
      content: SizedBox(
        width: 460,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (_isNew) ...[
                TextField(
                  key: const ValueKey('schedule-id'),
                  controller: _id,
                  decoration: field('id', hint: tr('字母、数字、- 和 _，如 morning-report')),
                ),
                const SizedBox(height: 10),
              ],
              TextField(
                key: const ValueKey('schedule-description'),
                controller: _description,
                decoration: field(tr('说明（可选）')),
              ),
              const SizedBox(height: 10),
              Row(
                children: [
                  Expanded(
                    flex: 3,
                    child: TextField(
                      key: const ValueKey('schedule-cron'),
                      controller: _cron,
                      decoration: field(tr('cron：分 时 日 月 周'), hint: tr('工作日 9 点：0 9 * * 1-5')),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    flex: 2,
                    child: TextField(
                      key: const ValueKey('schedule-offset'),
                      controller: _offset,
                      decoration: field(tr('时区'), hint: tr('北京时间 +08:00')),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 10),
              TextField(
                key: const ValueKey('schedule-text'),
                controller: _text,
                minLines: 2,
                maxLines: 6,
                decoration: field(tr('到点发出的消息')),
              ),
              const SizedBox(height: 10),
              DropdownButtonFormField<String>(
                key: const ValueKey('schedule-role'),
                initialValue: _role == _auto || state.roles.any((r) => r.id == _role) ? _role : _auto,
                isExpanded: true,
                decoration: field(tr('发给')),
                items: [
                  DropdownMenuItem(value: _auto, child: Text(tr('按路由规则分派'))),
                  for (final r in state.roles)
                    DropdownMenuItem(value: r.id, child: Text(tr('岗位：{displayName}', {'displayName': r.displayName}))),
                ],
                onChanged: (v) => setState(() {
                  _role = v ?? _auto;
                  _agent = '';
                }),
              ),
              if (_role != _auto) ...[
                const SizedBox(height: 10),
                DropdownButtonFormField<String>(
                  key: ValueKey('schedule-agent-$_role'),
                  initialValue: staff.any((a) => a.id == _agent) ? _agent : '',
                  isExpanded: true,
                  decoration: field(tr('员工')),
                  items: [
                    DropdownMenuItem(value: '', child: Text(tr('岗位里当前最空闲的'))),
                    for (final a in staff) DropdownMenuItem(value: a.id, child: Text(a.name)),
                  ],
                  onChanged: (v) => setState(() => _agent = v ?? ''),
                ),
                CheckboxListTile(
                  key: const ValueKey('schedule-escalate'),
                  contentPadding: EdgeInsets.zero,
                  controlAffinity: ListTileControlAffinity.leading,
                  value: _escalate,
                  onChanged: (v) => setState(() => _escalate = v ?? false),
                  title: Text(tr('用岗位的升级模型')),
                ),
              ],
              SwitchListTile(
                key: const ValueKey('schedule-enabled'),
                contentPadding: EdgeInsets.zero,
                value: _enabled,
                onChanged: (v) => setState(() => _enabled = v),
                title: Text(tr('启用')),
              ),
              Text(
                tr('改动存在主机上，不写回 ip.yaml；保存后马上按新的 cron 排下次运行，服务停机期间错过的不补跑。'),
                style: theme.textTheme.bodySmall?.copyWith(color: theme.hintColor),
              ),
              if (_error != null) ...[
                const SizedBox(height: 8),
                Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
              ],
            ],
          ),
        ),
      ),
      actions: [
        if (!_isNew)
          TextButton(
            key: const ValueKey('schedule-delete'),
            onPressed: _saving ? null : _delete,
            style: TextButton.styleFrom(foregroundColor: theme.colorScheme.error),
            child: Text(tr('删掉')),
          ),
        TextButton(onPressed: _saving ? null : () => Navigator.pop(context), child: Text(tr('取消'))),
        FilledButton(
          key: const ValueKey('schedule-save'),
          onPressed: _saving ? null : _save,
          child: _saving
              ? const SizedBox.square(dimension: 16, child: CircularProgressIndicator(strokeWidth: 2))
              : Text(tr('保存')),
        ),
      ],
    );
  }
}
