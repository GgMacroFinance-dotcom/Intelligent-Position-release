// “定时任务”页（F-18，只给“管理”权限）：看定时任务、下次和上次运行，立即运行一次。
// 2026-11-28 起还能新建、编辑、启停、删除（m2-spec D-46，backlog F-23 ⑧）：改动存在主机上，不写回 ip.yaml。

import 'dart:async';

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import '../../protocol/client.dart';
import '../../protocol/models.dart';
import '../common.dart';
import 'schedule_editor.dart';

class SchedulesPage extends StatefulWidget {
  const SchedulesPage({super.key});

  @override
  State<SchedulesPage> createState() => _SchedulesPageState();
}

class _SchedulesPageState extends State<SchedulesPage> {
  List<Schedule>? _schedules;
  String? _error;
  final _running = <String>{};

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final list = await AppScope.read(context).client.listSchedules();
      if (!mounted) return;
      setState(() {
        _schedules = list;
        _error = null;
      });
    } on RequestError catch (e) {
      if (mounted) setState(() => _error = tr('读不到定时任务：{e}', {'e': e}));
    }
  }

  final _toggling = <String>{};

  Future<void> _edit({Schedule? existing}) async {
    final list = await showScheduleEditor(context, existing: existing);
    if (list != null && mounted) setState(() => _schedules = list);
  }

  Future<void> _setEnabled(Schedule s, bool enabled) async {
    final client = AppScope.read(context).client;
    setState(() => _toggling.add(s.id));
    try {
      final list = await client.setScheduleEnabled(s.id, enabled: enabled);
      if (mounted) setState(() => _schedules = list);
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('没改成：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _toggling.remove(s.id));
    }
  }

  Future<void> _runNow(Schedule s) async {
    final state = AppScope.read(context);
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _running.add(s.id));
    try {
      final r = await state.client.runSchedule(s.id);
      await _load();
      messenger.showSnackBar(
        SnackBar(
          content: Text(tr('「{name}」已发出', {'name': s.description.isEmpty ? s.id : s.description})),
          action: SnackBarAction(label: tr('打开对话'), onPressed: () => state.openThreadFromAnywhere(r.message.threadId)),
        ),
      );
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('运行失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _running.remove(s.id));
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    final list = _schedules;
    if (_error != null) return EmptyHint(_error!);
    if (list == null) return const Center(child: CircularProgressIndicator());
    final newButton = Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
      child: Align(
        alignment: Alignment.centerLeft,
        child: FilledButton.tonalIcon(
          key: const ValueKey('schedule-new'),
          onPressed: state.connected ? () => _edit() : null,
          icon: const Icon(Icons.add),
          label: Text(tr('新建定时任务')),
        ),
      ),
    );
    if (list.isEmpty) {
      return ListView(
        children: [
          newButton,
          Padding(padding: EdgeInsets.all(16), child: Text(tr('还没有定时任务。可以在这里新建，也可以写在主机 ip.yaml 的 schedules 下。'))),
        ],
      );
    }
    return RefreshIndicator.adaptive(
      onRefresh: _load,
      child: ListView.separated(
        padding: const EdgeInsets.symmetric(vertical: 8),
        itemCount: list.length + 2,
        separatorBuilder: (_, i) => i == 0 ? const SizedBox.shrink() : const Divider(height: 1),
        itemBuilder: (context, index) {
          if (index == 0) return newButton;
          final i = index - 1;
          if (i == list.length) {
            return Padding(
              padding: const EdgeInsets.all(16),
              child: Text(
                tr('在这里新建和改的定时任务存在主机上，不写回 ip.yaml；ip.yaml 里的也能在这里改、停用、删除。立即运行不影响原定的下次运行。'),
                style: theme.textTheme.bodySmall,
              ),
            );
          }
          final s = list[i];
          final to = s.to;
          final target = to == null
              ? tr('按路由规则')
              : [
                  state.roleName(to.role),
                  if (to.agent != null) state.agentName(to.agent!),
                  if (to.escalate) tr('升级模型'),
                ].join(' · ');
          final last = s.lastRun;
          return Padding(
            key: ValueKey(s.id),
            padding: const EdgeInsets.fromLTRB(16, 12, 8, 12),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: 2,
                    children: [
                      Text(s.description.isEmpty ? s.id : s.description, style: theme.textTheme.titleSmall),
                      Text(s.text, maxLines: 3, overflow: TextOverflow.ellipsis, style: theme.textTheme.bodySmall),
                      Text(
                        tr('{cron}（UTC{utcOffset}）· 发给 {target}', {
                          'cron': s.cron,
                          'utcOffset': s.utcOffset,
                          'target': target,
                        }),
                        style: theme.textTheme.bodySmall,
                      ),
                      Text(
                        !s.enabled
                            ? tr('已停用')
                            : s.nextRunMs != null
                            ? tr('下次 {time}', {'time': formatTime(s.nextRunMs!)})
                            : tr('不会再运行'),
                        style: theme.textTheme.bodySmall,
                      ),
                      if (last == null)
                        Text(tr('还没运行过'), style: theme.textTheme.bodySmall)
                      else
                        Wrap(
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: [
                            Text(
                              last.ok
                                  ? tr('上次 {time} 成功', {'time': formatTime(last.atMs)})
                                  : tr('上次 {time} 失败：{detail}', {'time': formatTime(last.atMs), 'detail': last.detail}),
                              style: theme.textTheme.bodySmall?.copyWith(
                                color: last.ok ? null : theme.colorScheme.error,
                              ),
                            ),
                            if (last.threadId != null)
                              TextButton(
                                onPressed: () => state.openThreadFromAnywhere(last.threadId!),
                                child: Text(tr('对话')),
                              ),
                          ],
                        ),
                    ],
                  ),
                ),
                const SizedBox(width: 8),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Switch.adaptive(
                          key: ValueKey('schedule-enabled-${s.id}'),
                          value: s.enabled,
                          onChanged: _toggling.contains(s.id) || !state.connected ? null : (v) => _setEnabled(s, v),
                        ),
                        IconButton(
                          key: ValueKey('schedule-edit-${s.id}'),
                          tooltip: tr('编辑'),
                          onPressed: state.connected ? () => _edit(existing: s) : null,
                          icon: const Icon(Icons.edit_outlined),
                        ),
                      ],
                    ),
                    OutlinedButton(
                      onPressed: _running.contains(s.id) || !state.connected ? null : () => _runNow(s),
                      child: Text(_running.contains(s.id) ? tr('运行中…') : tr('立即运行')),
                    ),
                  ],
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}
