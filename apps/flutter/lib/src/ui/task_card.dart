// 一个任务的卡片：标题、说明、谁负责、受阻原因或结果，状态能直接改，标题和截止时间能改（m2-spec D-48）。
// 待办（F-14）和任务页（F-15）共用。

import 'package:flutter/material.dart';

import '../app_state.dart';
import '../l10n/l10n.dart';
import '../protocol/client.dart';
import '../protocol/models.dart';
import 'common.dart';

/// 任务状态的中文名，和控制台一样。
/// 人能选的任务状态。
Map<String, String> get taskStatusText => {
  'open': tr('待开始'),
  'in_progress': tr('进行中'),
  'blocked': tr('受阻'),
  'done': tr('已完成'),
  'cancelled': tr('已取消'),
};

/// 任务状态的中文名，含只由主机设置的“待验收”（m2-spec D-41）。
String taskStatusLabel(String status) => taskStatusText[status] ?? (status == 'pending_approval' ? tr('待验收') : status);

/// 谁负责、谁派的、什么时候更新的。
String taskMeta(AppState state, Task t) {
  final who = t.assignee != null ? state.agentName(t.assignee!) : (t.role ?? '—');
  final by = t.createdByName ?? (t.createdByAgent != null ? state.agentName(t.createdByAgent!) : tr('系统'));
  final due = t.dueMs;
  final dueText = due == null
      ? ''
      : (t.isOpen && due < DateTime.now().millisecondsSinceEpoch
            ? tr(' · 已过期 {time}', {'time': formatTime(due)})
            : tr(' · 截止 {time}', {'time': formatTime(due)}));
  return tr('{who} · 由 {by} 派 · {time}', {'who': who, 'by': by, 'time': formatTime(t.updatedAtMs)}) + dueText;
}

/// 执行对话、派活对话的跳转按钮。
List<Widget> threadLinks(Task t, void Function(String threadId) onOpenThread) => [
  for (final (id, label) in [(t.threadId, tr('执行对话')), (t.originThreadId, tr('派活对话'))])
    if (id != null)
      TextButton(
        style: TextButton.styleFrom(
          visualDensity: VisualDensity.compact,
          padding: const EdgeInsets.symmetric(horizontal: 8),
        ),
        onPressed: () => onOpenThread(id),
        child: Text(label),
      ),
];

/// 一个任务：标题、说明、谁负责、受阻原因或结果，状态能直接改（受阻的任务修好了就改回进行中，或者取消）。
class TaskCard extends StatefulWidget {
  const TaskCard({super.key, required this.task, required this.onOpenThread});

  final Task task;
  final void Function(String threadId) onOpenThread;

  @override
  State<TaskCard> createState() => _TaskCardState();
}

class _TaskCardState extends State<TaskCard> {
  bool _saving = false;

  Future<void> _setStatus(String status) async {
    if (status == widget.task.status) return;
    setState(() => _saving = true);
    try {
      await AppScope.read(context).updateTask(widget.task, status);
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('改状态失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _edit() async {
    final t = widget.task;
    final edited = await showDialog<_TaskEdit>(
      context: context,
      builder: (_) => _EditTaskDialog(task: t),
    );
    if (edited == null || !mounted) return;
    setState(() => _saving = true);
    try {
      await AppScope.read(context)
          .editTask(t, title: edited.title, dueMs: edited.due?.millisecondsSinceEpoch, clearDue: edited.due == null);
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('改任务失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = widget.task;
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    final muted = TextStyle(color: theme.hintColor);
    return Card(
      margin: const EdgeInsets.only(bottom: 12),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 12, 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(t.title, style: theme.textTheme.titleMedium),
            if (t.description.isNotEmpty) ...[const SizedBox(height: 2), Text(t.description, style: muted)],
            const SizedBox(height: 4),
            Text(taskMeta(state, t), style: theme.textTheme.bodySmall?.copyWith(color: theme.hintColor)),
            if (t.result case final r? when r.isNotEmpty) ...[
              const SizedBox(height: 8),
              Text(t.status == 'blocked' ? tr('受阻原因') : tr('结果'), style: theme.textTheme.labelMedium),
              MessageMarkdown(r, reportHint: t.assignee),
            ],
            const SizedBox(height: 4),
            Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: 4,
              children: [
                Text(tr('状态'), style: muted),
                DropdownButton<String>(
                  // 等验收（pending_approval）只由主机设置，不在可选项里：显示成提示，选“已完成”或“进行中”等于通过或打回。
                  value: taskStatusText.containsKey(t.status) ? t.status : null,
                  hint: Text(taskStatusLabel(t.status)),
                  isDense: true,
                  onChanged: _saving || !state.connected ? null : (v) => v == null ? null : _setStatus(v),
                  items: [
                    for (final MapEntry(key: v, value: label) in taskStatusText.entries)
                      DropdownMenuItem(value: v, child: Text(label)),
                  ],
                ),
                if (_saving) const SizedBox.square(dimension: 16, child: CircularProgressIndicator(strokeWidth: 2)),
                // 等验收的任务主机不让改（m2-spec D-41），结束了的也不用改。
                if (t.isOpen && !t.isPendingApproval)
                  TextButton(
                    style: TextButton.styleFrom(
                      visualDensity: VisualDensity.compact,
                      padding: const EdgeInsets.symmetric(horizontal: 8),
                    ),
                    onPressed: _saving || !state.connected ? null : _edit,
                    child: Text(tr('编辑')),
                  ),
                ...threadLinks(t, widget.onOpenThread),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// 改完的标题和截止时间；[due] 为空是不设截止时间。
typedef _TaskEdit = ({String title, DateTime? due});

/// 改任务的标题和截止时间。截止时间和新建任务一样，到那天的 23:59:59（本机时区）。
class _EditTaskDialog extends StatefulWidget {
  const _EditTaskDialog({required this.task});

  final Task task;

  @override
  State<_EditTaskDialog> createState() => _EditTaskDialogState();
}

class _EditTaskDialogState extends State<_EditTaskDialog> {
  late final _title = TextEditingController(text: widget.task.title);
  late DateTime? _due = widget.task.dueMs == null ? null : DateTime.fromMillisecondsSinceEpoch(widget.task.dueMs!);
  String? _error;

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  Future<void> _pickDue() async {
    final now = DateTime.now();
    final today = DateTime(now.year, now.month, now.day);
    final current = _due;
    final day = await showDatePicker(
      context: context,
      // 已经过期的截止时间也要能留着看，所以最早从它那天开始。
      firstDate: current != null && current.isBefore(today)
          ? DateTime(current.year, current.month, current.day)
          : today,
      lastDate: now.add(const Duration(days: 365 * 2)),
      initialDate: current ?? now,
      helpText: tr('截止日期'),
    );
    if (day != null) setState(() => _due = DateTime(day.year, day.month, day.day, 23, 59, 59));
  }

  void _save() {
    final title = _title.text.trim();
    if (title.isEmpty) {
      setState(() => _error = tr('请写任务标题'));
      return;
    }
    Navigator.of(context).pop<_TaskEdit>((title: title, due: _due));
  }

  @override
  Widget build(BuildContext context) {
    final due = _due;
    return AlertDialog(
      title: Text(tr('编辑任务')),
      content: SizedBox(
        width: 360,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextField(
              controller: _title,
              autofocus: true,
              decoration: InputDecoration(labelText: tr('标题'), errorText: _error),
              onSubmitted: (_) => _save(),
            ),
            const SizedBox(height: 12),
            Row(
              children: [
                Expanded(
                  child: OutlinedButton.icon(
                    onPressed: _pickDue,
                    icon: const Icon(Icons.event),
                    label: Text(
                      due == null
                          ? tr('截止日期：不设')
                          : tr('截止 {year}-{month}-{day}', {'year': due.year, 'month': due.month, 'day': due.day}),
                    ),
                  ),
                ),
                if (due != null)
                  IconButton(
                    tooltip: tr('不设截止日期'),
                    onPressed: () => setState(() => _due = null),
                    icon: const Icon(Icons.close),
                  ),
              ],
            ),
          ],
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.of(context).pop(), child: Text(tr('取消'))),
        FilledButton(onPressed: _save, child: Text(tr('保存'))),
      ],
    );
  }
}
