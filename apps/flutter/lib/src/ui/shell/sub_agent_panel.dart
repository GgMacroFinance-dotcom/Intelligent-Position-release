// 组长行星麾下「执行小兵（石雕卫星 Bot）」的三栏下钻面板、组长左栏编制卡片与新建弹窗（方案 1 + Q1=C + Q4=1，2026-11-27）。
//
// 设计原则（参考 duskbot `RoomPanel` / `SheetPush` / `ActivityRun` 与 Cursor / OpenClaw 子代理面包屑）：
//   1. 不在玻璃窗上再套弹窗栈，而是与组长共享同一个 macOS Liquid Glass 三栏浮空窗原位切换：
//      - 组长左栏展示精简的「麾下小兵」卡片（支持 `+ 添小兵` 与 `全部暂停` 级联控制）；
//      - 点任意小兵（或直接点天穹上绕行的石雕月牙/星星）即原位切入 [SubAgentPanel]，顶部与左栏均有清晰的
//        `← 返回组长 · {组长名}` 面包屑，支持同组小兵一键切换；
//   2. 中心执行流遵循上下文隔离：工具调用记录默认折叠在 `ActivityRun` 风格摘要条内，人类可直接在底部向该小兵
//      插话纠偏（`steerSubAgent`），绝不污染组长主对话流；
//   3. 右栏三页 Inspector（`概况 / 在做什么 / 高级`）支持实时切换 4 种可爱石雕形态、常驻/临时编配、暂停/恢复与工具开关；
//   4. 后端暂不执行，当前前端本地闭环演示，协议契约与 `TODO(backend-subagents)` 集中在 `sub_agent.dart`。

import 'package:flutter/material.dart';

import '../../app_state.dart';
import '../../l10n/l10n.dart';
import '../../star_map.dart';
import '../common.dart';
import '../model_slot_picker.dart';
import '../roles_page.dart' show usd;
import 'agent_panel.dart' show SidebarConnectionFoot;
import 'agent_sheet.dart';
import 'stone_charm.dart';
import 'sub_agent.dart';
import 'tokens.dart';

Color _subStatusColor(SubAgentStatus status, Shell s) => switch (status) {
  SubAgentStatus.running => const Color(0xFF1A9E38),
  SubAgentStatus.waiting => s.warning,
  SubAgentStatus.done => s.accent,
  SubAgentStatus.failed => s.danger,
  SubAgentStatus.paused => const Color(0xFF8C7B63),
  SubAgentStatus.idle => s.inkTertiary,
};

double _seedForId(String id) => ((id.hashCode & 0x7fffffff) % 313) / 313.0;

/// 组长三栏大窗左栏里的「麾下小兵」紧凑卡片（仅非太阳组长行星显示）。
class LeadSquadSidebarSection extends StatelessWidget {
  const LeadSquadSidebarSection({
    super.key,
    required this.parentAgentId,
    required this.parentName,
    required this.onSelectSubAgent,
  });

  final String parentAgentId;
  final String parentName;
  final ValueChanged<String> onSelectSubAgent;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    final subs = state.subAgentsForParent(parentAgentId);
    final hasActive = subs.any(state.canPauseSubAgent);

    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 4, 10, 6),
      child: Container(
        key: ValueKey('lead-squad-section-$parentAgentId'),
        padding: const EdgeInsets.fromLTRB(9, 8, 9, 8),
        decoration: ShapeDecoration(
          color: s.raised.withValues(alpha: 0.64),
          shape: RoundedSuperellipseBorder(
            borderRadius: BorderRadius.circular(12),
            side: BorderSide(color: s.edge, width: 0.7),
          ),
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Text(
                  tr('麾下小兵'),
                  style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: s.inkSecondary),
                ),
                if (subs.isNotEmpty) ...[
                  const SizedBox(width: 5),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 5.5, vertical: 1),
                    decoration: BoxDecoration(
                      color: s.inkTertiary.withValues(alpha: 0.12),
                      borderRadius: BorderRadius.circular(999),
                    ),
                    child: Text(
                      '${subs.length}',
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.w600,
                        color: s.inkSecondary,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                ],
                const Spacer(),
                if (hasActive)
                  Tooltip(
                    message: tr('级联暂停本组长麾下全部活跃小兵'),
                    child: InkWell(
                      key: ValueKey('lead-stop-subagents-$parentAgentId'),
                      onTap: () => state.stopSubAgentsForLead(parentAgentId),
                      borderRadius: BorderRadius.circular(6),
                      hoverColor: s.raisedHover,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                        child: Text(
                          tr('全停'),
                          style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w600, color: s.warning),
                        ),
                      ),
                    ),
                  ),
                const SizedBox(width: 2),
                Tooltip(
                  message: tr('为「{parentName}」添一名环绕执行的石雕小兵', {'parentName': parentName}),
                  child: InkWell(
                    key: ValueKey('lead-add-subagent-$parentAgentId'),
                    onTap: () async {
                      final created = await showCreateSubAgentDialog(
                        context,
                        parentAgentId: parentAgentId,
                        parentName: parentName,
                      );
                      if (created != null && context.mounted) {
                        onSelectSubAgent(created.id);
                      }
                    },
                    borderRadius: BorderRadius.circular(6),
                    hoverColor: s.raisedHover,
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 2),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Icon(Icons.add_rounded, size: 13, color: s.accent),
                          const SizedBox(width: 1),
                          Text(
                            tr('添小兵'),
                            style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: s.accent),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ],
            ),
            const SizedBox(height: 6),
            if (subs.isEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(2, 2, 2, 2),
                child: Text(
                  tr('暂无石雕小兵，点「+ 添小兵」即可环绕此行星协同执行。'),
                  style: TextStyle(fontSize: 11, color: s.inkTertiary, height: 1.4),
                ),
              )
            else
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 162),
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (final sub in subs)
                        _LeadSubAgentRow(
                          key: ValueKey('lead-subagent-row-${sub.id}'),
                          sub: sub,
                          onTap: () => onSelectSubAgent(sub.id),
                        ),
                    ],
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _LeadSubAgentRow extends StatelessWidget {
  const _LeadSubAgentRow({super.key, required this.sub, required this.onTap});

  final SubAgentRecord sub;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    final dotColor = _subStatusColor(sub.status, s);
    final isEphemeral = sub.lifecycle == SubAgentLifecycle.ephemeral;
    return ClipRSuperellipse(
      borderRadius: BorderRadius.circular(9),
      child: InkWell(
        onTap: onTap,
        hoverColor: s.raisedHover,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 5.5),
          child: Row(
            children: [
              StoneCharm(
                style: sub.charm,
                tone: sub.tone,
                size: 22,
                status: sub.status,
                ephemeral: isEphemeral,
                seed: _seedForId(sub.id),
              ),
              const SizedBox(width: 7),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Flexible(
                          child: Text(
                            sub.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: s.ink),
                          ),
                        ),
                        const SizedBox(width: 4),
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 4.5, vertical: 0.5),
                          decoration: BoxDecoration(
                            color: isEphemeral ? const Color(0x181F63C6) : s.inkTertiary.withValues(alpha: 0.11),
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Text(
                            sub.lifecycle.label,
                            style: TextStyle(
                              fontSize: 9.5,
                              fontWeight: FontWeight.w600,
                              color: isEphemeral ? const Color(0xFF1F63C6) : s.inkSecondary,
                            ),
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 1.5),
                    Row(
                      children: [
                        Container(
                          width: 5,
                          height: 5,
                          decoration: BoxDecoration(color: dotColor, shape: BoxShape.circle),
                        ),
                        const SizedBox(width: 4.5),
                        Expanded(
                          child: Text(
                            sub.currentAction,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(fontSize: 10.5, color: s.inkTertiary),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
              Icon(Icons.chevron_right_rounded, size: 15, color: s.inkTertiary),
            ],
          ),
        ),
      ),
    );
  }
}

/// 在组长面板或小兵面板里呼出的「添加石雕小兵」轻弹窗（4 种可爱石雕形态 + 常驻/临时切换）。
Future<SubAgentRecord?> showCreateSubAgentDialog(
  BuildContext context, {
  required String parentAgentId,
  required String parentName,
}) {
  return showDialog<SubAgentRecord>(
    context: context,
    barrierColor: const Color(0x52081028),
    builder: (_) => _CreateSubAgentDialog(parentAgentId: parentAgentId, parentName: parentName),
  );
}

class _CreateSubAgentDialog extends StatefulWidget {
  const _CreateSubAgentDialog({required this.parentAgentId, required this.parentName});

  final String parentAgentId;
  final String parentName;

  @override
  State<_CreateSubAgentDialog> createState() => _CreateSubAgentDialogState();
}

class _CreateSubAgentDialogState extends State<_CreateSubAgentDialog> {
  final _nameCtrl = TextEditingController();
  final _specCtrl = TextEditingController();
  final _modelCtrl = TextEditingController();
  var _charm = StoneCharmStyle.crescent;
  var _tone = StoneCharmTone.stone;
  var _lifecycle = SubAgentLifecycle.persistent;
  var _tools = true;
  String? _error;

  @override
  void dispose() {
    _nameCtrl.dispose();
    _specCtrl.dispose();
    _modelCtrl.dispose();
    super.dispose();
  }

  void _submit() {
    final name = _nameCtrl.text.trim();
    if (name.isEmpty) {
      setState(() => _error = tr('先给这颗石雕小兵起个名字吧'));
      return;
    }
    final state = AppScope.read(context);
    final messenger = ScaffoldMessenger.maybeOf(context);
    final created = state.createSubAgent(
      CreateSubAgentDraft(
        parentAgentId: widget.parentAgentId,
        name: name,
        charm: _charm,
        tone: _tone,
        specialty: _specCtrl.text.trim(),
        lifecycle: _lifecycle,
        model: _modelCtrl.text.trim().isEmpty ? null : _modelCtrl.text.trim(),
        tools: _tools,
      ),
    );
    _reportSyncError(state, messenger);
    Navigator.of(context).pop(created);
  }

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    final isEphemeral = _lifecycle == SubAgentLifecycle.ephemeral;

    return Dialog(
      backgroundColor: Colors.transparent,
      insetPadding: const EdgeInsets.symmetric(horizontal: 24, vertical: 20),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 424),
        child: DecoratedBox(
          decoration: ShapeDecoration(
            color: const Color(0xF5F6F8FC),
            shape: RoundedSuperellipseBorder(
              borderRadius: BorderRadius.circular(22),
              side: const BorderSide(color: Color(0xCCFFFFFF), width: 1),
            ),
            shadows: const [
              BoxShadow(color: Color(0x470B1433), offset: Offset(0, 18), blurRadius: 42, spreadRadius: -10),
            ],
          ),
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(20, 18, 20, 18),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            tr('为「{parentName}」添加小兵', {'parentName': widget.parentName}),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(fontSize: 15, fontWeight: FontWeight.w700, color: s.ink),
                          ),
                          const SizedBox(height: 2),
                          Text(tr('作为石雕小卫星环绕在组长行星副轨道上独立执行'), style: TextStyle(fontSize: 11.5, color: s.inkTertiary)),
                        ],
                      ),
                    ),
                    IconButton(
                      onPressed: () => Navigator.of(context).pop(),
                      icon: Icon(Icons.close_rounded, size: 18, color: s.inkTertiary),
                      visualDensity: VisualDensity.compact,
                    ),
                  ],
                ),
                const SizedBox(height: 14),
                // 迷你夜空石雕预览舞台
                Container(
                  height: 92,
                  decoration: ShapeDecoration(
                    gradient: const RadialGradient(
                      center: Alignment(0, -0.1),
                      radius: 1.15,
                      colors: [Color(0xFF284688), Color(0xFF162854), Color(0xFF0E1A39)],
                    ),
                    shape: RoundedSuperellipseBorder(
                      borderRadius: BorderRadius.circular(16),
                      side: const BorderSide(color: Color(0x33FFE9BE), width: 0.8),
                    ),
                  ),
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      StoneCharm(
                        style: _charm,
                        tone: _tone,
                        size: 62,
                        status: isEphemeral ? SubAgentStatus.running : SubAgentStatus.idle,
                        ephemeral: isEphemeral,
                        highlighted: true,
                      ),
                      const SizedBox(width: 14),
                      Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '${_charm.label} · ${_tone.label}',
                            style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600, color: Color(0xFFFDF7E8)),
                          ),
                          const SizedBox(height: 3),
                          Text(
                            isEphemeral
                                ? tr('临时任务分身 · 轻透星辉')
                                : (_tone == StoneCharmTone.gold ? tr('常驻编制卫星 · 文艺复兴古法鎏金') : tr('常驻编制卫星 · 温润石灰岩雕')),
                            style: const TextStyle(fontSize: 11.5, color: Color(0xB8E2EBFF)),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 12),
                // 4 种可爱石雕形态选择
                Row(
                  children: [
                    for (var i = 0; i < StoneCharmStyle.values.length; i++) ...[
                      if (i > 0) const SizedBox(width: 7),
                      Expanded(
                        child: _CharmOptionTile(
                          key: ValueKey('subagent-charm-${StoneCharmStyle.values[i].name}'),
                          style: StoneCharmStyle.values[i],
                          tone: _tone,
                          selected: _charm == StoneCharmStyle.values[i],
                          onTap: () => setState(() => _charm = StoneCharmStyle.values[i]),
                        ),
                      ),
                    ],
                  ],
                ),
                const SizedBox(height: 9),
                _CharmTonePicker(keyPrefix: 'subagent-tone', tone: _tone, onChanged: (t) => setState(() => _tone = t)),
                const SizedBox(height: 14),
                Text(
                  tr('小兵名称'),
                  style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: s.inkSecondary),
                ),
                const SizedBox(height: 5),
                TextField(
                  key: const ValueKey('subagent-name-input'),
                  controller: _nameCtrl,
                  autofocus: true,
                  textInputAction: TextInputAction.next,
                  onChanged: (_) {
                    if (_error != null) setState(() => _error = null);
                  },
                  onSubmitted: (_) => _submit(),
                  decoration: InputDecoration(hintText: tr('例如：检索兵、核验兵、摘录兵'), errorText: _error),
                ),
                const SizedBox(height: 12),
                Text(
                  tr('编配方式'),
                  style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: s.inkSecondary),
                ),
                const SizedBox(height: 6),
                Row(
                  children: [
                    Expanded(
                      child: _LifecycleChoiceCard(
                        key: const ValueKey('subagent-lifecycle-persistent'),
                        title: tr('常驻小兵'),
                        subtitle: tr('长期环绕组长行星待命'),
                        selected: _lifecycle == SubAgentLifecycle.persistent,
                        onTap: () => setState(() => _lifecycle = SubAgentLifecycle.persistent),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: _LifecycleChoiceCard(
                        key: const ValueKey('subagent-lifecycle-ephemeral'),
                        title: tr('临时任务兵'),
                        subtitle: tr('拆活临时派出，做完可收起'),
                        selected: _lifecycle == SubAgentLifecycle.ephemeral,
                        onTap: () => setState(() => _lifecycle = SubAgentLifecycle.ephemeral),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 12),
                Text(
                  tr('职责与隔离指令（选填）'),
                  style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: s.inkSecondary),
                ),
                const SizedBox(height: 5),
                TextField(
                  key: const ValueKey('subagent-specialty-input'),
                  controller: _specCtrl,
                  maxLines: 2,
                  minLines: 2,
                  decoration: InputDecoration(hintText: tr('说明它专门替组长处理哪一类执行子任务…')),
                ),
                const SizedBox(height: 10),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        key: const ValueKey('subagent-model-input'),
                        controller: _modelCtrl,
                        decoration: InputDecoration(
                          hintText: tr('覆盖模型（留空继承组长模型）'),
                          suffixIcon: ModelSlotPicker(controller: _modelCtrl),
                        ),
                      ),
                    ),
                    const SizedBox(width: 10),
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(tr('工具'), style: TextStyle(fontSize: 12, color: s.inkSecondary)),
                        const SizedBox(width: 4),
                        Switch(value: _tools, onChanged: (v) => setState(() => _tools = v)),
                      ],
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Text(
                  tr('前端本地闭环 · 预留 spawn_sub_agent RPC 与预算继承，后端接入后自动同步。'),
                  style: TextStyle(fontSize: 11, color: s.inkTertiary),
                ),
                const SizedBox(height: 14),
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [
                    OutlinedButton(
                      onPressed: () => Navigator.of(context).pop(),
                      child: Text(tr('取消'), style: TextStyle(fontSize: 12.5)),
                    ),
                    const SizedBox(width: 8),
                    FilledButton(
                      key: const ValueKey('subagent-create-submit'),
                      onPressed: _submit,
                      child: Text(tr('添加到组长旁'), style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600)),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _CharmOptionTile extends StatelessWidget {
  const _CharmOptionTile({
    super.key,
    required this.style,
    required this.tone,
    required this.selected,
    required this.onTap,
  });

  final StoneCharmStyle style;
  final StoneCharmTone tone;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return ClipRSuperellipse(
      borderRadius: BorderRadius.circular(12),
      child: Material(
        color: selected ? const Color(0xFF1A2F63) : s.inset,
        child: InkWell(
          onTap: onTap,
          child: Container(
            padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 4),
            decoration: ShapeDecoration(
              shape: RoundedSuperellipseBorder(
                borderRadius: BorderRadius.circular(12),
                side: BorderSide(color: selected ? const Color(0xCCFFE9BC) : s.edge, width: selected ? 1.1 : 0.7),
              ),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                StoneCharm(style: style, tone: tone, size: 32, highlighted: selected),
                const SizedBox(height: 4),
                Text(
                  style.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 10.5,
                    fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                    color: selected ? const Color(0xFFFDF7E8) : s.inkSecondary,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// 白石 / 鎏金 材质配色紧凑双选切换器（新建弹窗与右栏 Inspector 共用）。
class _CharmTonePicker extends StatelessWidget {
  const _CharmTonePicker({required this.keyPrefix, required this.tone, required this.onChanged});

  final String keyPrefix;
  final StoneCharmTone tone;
  final ValueChanged<StoneCharmTone> onChanged;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return Row(
      children: [
        for (var i = 0; i < StoneCharmTone.values.length; i++) ...[
          if (i > 0) const SizedBox(width: 7),
          Expanded(
            child: () {
              final t = StoneCharmTone.values[i];
              final selected = tone == t;
              final isGold = t == StoneCharmTone.gold;
              return ClipRSuperellipse(
                borderRadius: BorderRadius.circular(10),
                child: Material(
                  color: selected ? (isGold ? const Color(0x26D99B26) : s.accent.withValues(alpha: 0.11)) : s.inset,
                  child: InkWell(
                    key: ValueKey('$keyPrefix-${t.name}'),
                    onTap: () => onChanged(t),
                    child: Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6.5),
                      decoration: ShapeDecoration(
                        shape: RoundedSuperellipseBorder(
                          borderRadius: BorderRadius.circular(10),
                          side: BorderSide(
                            color: selected ? (isGold ? const Color(0xFFC98B20) : s.accent) : s.edge,
                            width: selected ? 1.05 : 0.7,
                          ),
                        ),
                      ),
                      child: Row(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          Container(
                            width: 11,
                            height: 11,
                            decoration: BoxDecoration(
                              shape: BoxShape.circle,
                              gradient: RadialGradient(
                                center: const Alignment(-0.3, -0.3),
                                colors: isGold
                                    ? const [Color(0xFFFFF7D4), Color(0xFFF0C667), Color(0xFFB57B24)]
                                    : const [Color(0xFFFFFCF2), Color(0xFFE8E0CF), Color(0xFF9EA5B5)],
                              ),
                              border: Border.all(
                                color: isGold ? const Color(0x885E3A0E) : const Color(0x66485066),
                                width: 0.6,
                              ),
                            ),
                          ),
                          const SizedBox(width: 6),
                          Text(
                            t.label,
                            style: TextStyle(
                              fontSize: 11.5,
                              fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                              color: selected ? (isGold ? const Color(0xFF8C580B) : s.accent) : s.inkSecondary,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              );
            }(),
          ),
        ],
      ],
    );
  }
}

class _LifecycleChoiceCard extends StatelessWidget {
  const _LifecycleChoiceCard({
    super.key,
    required this.title,
    required this.subtitle,
    required this.selected,
    required this.onTap,
  });

  final String title;
  final String subtitle;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return ClipRSuperellipse(
      borderRadius: BorderRadius.circular(12),
      child: Material(
        color: selected ? s.accent.withValues(alpha: 0.11) : s.inset,
        child: InkWell(
          onTap: onTap,
          child: Container(
            padding: const EdgeInsets.fromLTRB(10, 8, 10, 8),
            decoration: ShapeDecoration(
              shape: RoundedSuperellipseBorder(
                borderRadius: BorderRadius.circular(12),
                side: BorderSide(color: selected ? s.accent : s.edge, width: selected ? 1.1 : 0.7),
              ),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: selected ? s.accent : s.ink),
                ),
                const SizedBox(height: 2),
                Text(subtitle, style: TextStyle(fontSize: 10.5, color: s.inkTertiary)),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// 方案 1：小兵原位三栏下钻面板（复用同一个 Liquid Glass 三栏大窗骨架，带返回组长面包屑、隔离执行流与右栏 Inspector）。
class SubAgentPanel extends StatefulWidget {
  const SubAgentPanel({
    super.key,
    required this.map,
    required this.parentBody,
    required this.subAgent,
    required this.detailOpen,
    required this.expanded,
    required this.onBackToLead,
    required this.onSelectSubAgent,
    required this.onToggleDetail,
    required this.onClose,
    this.onToggleExpand,
  });

  final StarMap map;
  final BotBody parentBody;
  final SubAgentRecord subAgent;
  final bool detailOpen;
  final bool expanded;
  final VoidCallback onBackToLead;
  final ValueChanged<String> onSelectSubAgent;
  final VoidCallback onToggleDetail;
  final VoidCallback onClose;
  final VoidCallback? onToggleExpand;

  @override
  State<SubAgentPanel> createState() => _SubAgentPanelState();
}

enum _SubDetailTab {
  overview('概况'),
  doing('在做什么'),
  advanced('高级');

  const _SubDetailTab(this._label);
  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);
}

class _SubAgentPanelState extends State<SubAgentPanel> {
  final _steerCtrl = TextEditingController();
  bool _activityExpanded = false;
  var _tab = _SubDetailTab.overview;

  @override
  void initState() {
    super.initState();
    _pull();
  }

  @override
  void didUpdateWidget(SubAgentPanel old) {
    super.didUpdateWidget(old);
    if (old.subAgent.id != widget.subAgent.id) {
      _activityExpanded = false;
      _steerCtrl.clear();
      _pull();
    }
  }

  /// 主机上的小兵：打开面板时拉他最近的对话（m2-spec D-54）。
  void _pull() {
    final id = widget.subAgent.id;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      AppScope.read(context).refreshSubAgentFromHost(id).catchError((_) {});
    });
  }

  @override
  void dispose() {
    _steerCtrl.dispose();
    super.dispose();
  }

  void _sendSteer() {
    final text = _steerCtrl.text.trim();
    if (text.isEmpty) return;
    final state = AppScope.read(context);
    final messenger = ScaffoldMessenger.maybeOf(context);
    state.steerSubAgent(widget.subAgent.id, text);
    _reportSyncError(state, messenger);
    _steerCtrl.clear();
  }

  Future<void> _addSibling() async {
    final created = await showCreateSubAgentDialog(
      context,
      parentAgentId: widget.parentBody.agent.id,
      parentName: widget.parentBody.agent.name,
    );
    if (created != null && mounted) {
      widget.onSelectSubAgent(created.id);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    final sub = widget.subAgent;
    final parent = widget.parentBody;
    final siblings = state.subAgentsForParent(parent.agent.id);
    final statusColor = _subStatusColor(sub.status, s);
    final isEphemeral = sub.lifecycle == SubAgentLifecycle.ephemeral;
    final toolSteps = [
      for (final st in sub.steps)
        if (st.kind == SubAgentStepKind.tool) st,
    ];
    final streamSteps = [
      for (final st in sub.steps)
        if (st.kind != SubAgentStepKind.tool) st,
    ];

    return Row(
      key: ValueKey('subagent-panel-${sub.id}'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // 左栏（232px）：红绿灯 + 返回组长 + 同组小兵快切 + 单兵启停/解散 + 底部连接
        SizedBox(
          width: 232,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SheetDragRegion(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(14, FrostedSheet.innerInset, 10, 0),
                  child: SizedBox(
                    height: 42,
                    child: Row(
                      children: [
                        MacTrafficLights(
                          onClose: widget.onClose,
                          onToggleExpand: widget.onToggleExpand,
                          expanded: widget.expanded,
                        ),
                        const Spacer(),
                        GlassIconButton(
                          key: const ValueKey('subagent-sidebar-add'),
                          icon: Icons.add_rounded,
                          tooltip: tr('再添一名小兵'),
                          iconSize: 16,
                          onPressed: _addSibling,
                        ),
                      ],
                    ),
                  ),
                ),
              ),
              // 面包屑返回组长入口
              Padding(
                padding: const EdgeInsets.fromLTRB(10, 4, 10, 6),
                child: ClipRSuperellipse(
                  borderRadius: BorderRadius.circular(11),
                  child: Material(
                    color: s.raised.withValues(alpha: 0.72),
                    child: InkWell(
                      key: const ValueKey('subagent-back-to-lead'),
                      onTap: widget.onBackToLead,
                      hoverColor: s.raisedHover,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                        child: Row(
                          children: [
                            Icon(Icons.arrow_back_ios_new_rounded, size: 12.5, color: s.accent),
                            const SizedBox(width: 6),
                            Expanded(
                              child: Text(
                                tr('返回组长 · {agentName}', {'agentName': parent.agent.name}),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: s.accent),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 4, 12, 6),
                child: Text(
                  tr('同组小兵（{siblingsCount}）', {'siblingsCount': siblings.length}),
                  style: TextStyle(
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                    color: s.inkTertiary,
                    letterSpacing: 0.3,
                  ),
                ),
              ),
              Expanded(
                child: ListView(
                  padding: const EdgeInsets.only(bottom: 8),
                  children: [
                    for (final sib in siblings)
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 1.5),
                        child: DecoratedBox(
                          decoration: ShapeDecoration(
                            color: sib.id == sub.id ? s.raised : Colors.transparent,
                            shape: RoundedSuperellipseBorder(borderRadius: BorderRadius.circular(11)),
                            shadows: sib.id == sub.id
                                ? const [BoxShadow(color: Color(0x120E183A), offset: Offset(0, 1), blurRadius: 4)]
                                : null,
                          ),
                          child: ClipRSuperellipse(
                            borderRadius: BorderRadius.circular(11),
                            child: InkWell(
                              key: ValueKey('subagent-sibling-${sib.id}'),
                              hoverColor: s.raisedHover,
                              onTap: () => widget.onSelectSubAgent(sib.id),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 7.5),
                                child: Row(
                                  children: [
                                    StoneCharm(
                                      style: sib.charm,
                                      tone: sib.tone,
                                      size: 22,
                                      status: sib.status,
                                      ephemeral: sib.lifecycle == SubAgentLifecycle.ephemeral,
                                      highlighted: sib.id == sub.id,
                                      seed: _seedForId(sib.id),
                                    ),
                                    const SizedBox(width: 8),
                                    Expanded(
                                      child: Column(
                                        crossAxisAlignment: CrossAxisAlignment.start,
                                        children: [
                                          Text(
                                            sib.name,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: TextStyle(
                                              fontSize: 12.5,
                                              fontWeight: sib.id == sub.id ? FontWeight.w600 : FontWeight.w500,
                                              color: s.ink,
                                            ),
                                          ),
                                          const SizedBox(height: 1),
                                          Text(
                                            '${sib.lifecycle.label} · ${sib.status.label}',
                                            style: TextStyle(fontSize: 10.5, color: s.inkTertiary),
                                          ),
                                        ],
                                      ),
                                    ),
                                    Container(
                                      width: 6,
                                      height: 6,
                                      decoration: BoxDecoration(
                                        color: _subStatusColor(sib.status, s),
                                        shape: BoxShape.circle,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              // 单兵隔离启停与解散快捷条
              Padding(
                padding: const EdgeInsets.fromLTRB(10, 4, 10, 2),
                child: Row(
                  children: [
                    Expanded(
                      child: OutlinedButton.icon(
                        key: ValueKey('subagent-toggle-pause-${sub.id}'),
                        onPressed: () => state.toggleSubAgentPause(sub.id),
                        style: OutlinedButton.styleFrom(
                          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
                          visualDensity: VisualDensity.compact,
                        ),
                        icon: Icon(
                          state.canPauseSubAgent(sub) ? Icons.pause_rounded : Icons.play_arrow_rounded,
                          size: 14,
                        ),
                        label: Text(
                          state.canPauseSubAgent(sub) ? tr('暂停') : tr('恢复'),
                          style: const TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600),
                        ),
                      ),
                    ),
                    const SizedBox(width: 6),
                    OutlinedButton.icon(
                      key: ValueKey('subagent-remove-${sub.id}'),
                      onPressed: () {
                        final messenger = ScaffoldMessenger.maybeOf(context);
                        state.removeSubAgent(sub.id);
                        _reportSyncError(state, messenger);
                        widget.onBackToLead();
                      },
                      style: OutlinedButton.styleFrom(
                        foregroundColor: s.danger,
                        side: BorderSide(color: s.danger.withValues(alpha: 0.35)),
                        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
                        visualDensity: VisualDensity.compact,
                      ),
                      icon: const Icon(Icons.delete_outline_rounded, size: 14),
                      label: Text(
                        isEphemeral ? tr('收起') : tr('解散'),
                        style: const TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600),
                      ),
                    ),
                  ],
                ),
              ),
              const SidebarConnectionFoot(),
            ],
          ),
        ),

        // 中间栏：同心圆角内嵌面（面包屑顶栏 + 折叠工具动作摘要 + 隔离执行流 + 人类插话纠偏框）
        Expanded(
          child: GlassSurface(
            margin: EdgeInsets.fromLTRB(
              0,
              FrostedSheet.innerInset,
              widget.detailOpen ? 0 : FrostedSheet.innerInset,
              FrostedSheet.innerInset,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SheetDragRegion(
                  child: SizedBox(
                    height: 42,
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(12, 0, 10, 0),
                      child: Row(
                        children: [
                          Expanded(
                            child: Row(
                              children: [
                                InkWell(
                                  key: const ValueKey('subagent-header-back'),
                                  onTap: widget.onBackToLead,
                                  borderRadius: BorderRadius.circular(8),
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
                                    child: Row(
                                      mainAxisSize: MainAxisSize.min,
                                      children: [
                                        Icon(Icons.arrow_back_ios_new_rounded, size: 12, color: s.inkSecondary),
                                        const SizedBox(width: 4),
                                        Text(
                                          parent.agent.name,
                                          style: TextStyle(
                                            fontSize: 12.5,
                                            fontWeight: FontWeight.w500,
                                            color: s.inkSecondary,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                                Padding(
                                  padding: const EdgeInsets.symmetric(horizontal: 2),
                                  child: Text('/', style: TextStyle(fontSize: 12.5, color: s.inkTertiary)),
                                ),
                                const SizedBox(width: 4),
                                StoneCharm(
                                  style: sub.charm,
                                  tone: sub.tone,
                                  size: 20,
                                  status: sub.status,
                                  ephemeral: isEphemeral,
                                  seed: _seedForId(sub.id),
                                ),
                                const SizedBox(width: 7),
                                Flexible(
                                  child: Text(
                                    sub.name,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: 14,
                                      fontWeight: FontWeight.w600,
                                      color: s.ink,
                                      letterSpacing: -0.1,
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 7),
                                Tooltip(
                                  message: tr('查看或切换石雕形态与配色'),
                                  child: InkWell(
                                    key: const ValueKey('subagent-header-charm-pill'),
                                    borderRadius: BorderRadius.circular(999),
                                    onTap: () {
                                      setState(() => _tab = _SubDetailTab.overview);
                                      if (!widget.detailOpen) widget.onToggleDetail();
                                    },
                                    child: Container(
                                      padding: const EdgeInsets.symmetric(horizontal: 6.5, vertical: 2),
                                      decoration: BoxDecoration(
                                        color: isEphemeral
                                            ? const Color(0x1A1F63C6)
                                            : s.inkTertiary.withValues(alpha: 0.10),
                                        borderRadius: BorderRadius.circular(999),
                                      ),
                                      child: Text(
                                        '${sub.lifecycle.label} · ${sub.charm.label}',
                                        style: TextStyle(
                                          fontSize: 10.5,
                                          fontWeight: FontWeight.w600,
                                          color: isEphemeral ? const Color(0xFF1F63C6) : s.inkSecondary,
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 6),
                                Container(
                                  padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                                  decoration: BoxDecoration(
                                    color: statusColor.withValues(alpha: 0.12),
                                    borderRadius: BorderRadius.circular(999),
                                  ),
                                  child: Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      Container(
                                        width: 5.5,
                                        height: 5.5,
                                        decoration: BoxDecoration(color: statusColor, shape: BoxShape.circle),
                                      ),
                                      const SizedBox(width: 4),
                                      Text(
                                        sub.status.label,
                                        style: TextStyle(
                                          fontSize: 10.5,
                                          fontWeight: FontWeight.w600,
                                          color: statusColor,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                          const SizedBox(width: 8),
                          GlassIconButton(
                            icon: widget.detailOpen ? Icons.view_sidebar : Icons.view_sidebar_outlined,
                            tooltip: widget.detailOpen ? tr('收起小兵详情') : tr('展开小兵详情'),
                            active: widget.detailOpen,
                            onPressed: widget.onToggleDetail,
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
                Container(height: 0.5, color: s.edge),
                // 上下文隔离轻提示条
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6.5),
                  color: s.notice,
                  child: Row(
                    children: [
                      Icon(Icons.shield_outlined, size: 13.5, color: s.inkSecondary),
                      const SizedBox(width: 6),
                      Expanded(
                        child: Text(
                          tr('隔离执行上下文 · 在此插话纠偏仅作用于「{subName}」，不会污染组长「{agentName}」的主对话', {
                            'subName': sub.name,
                            'agentName': parent.agent.name,
                          }),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: 11.5, color: s.inkSecondary),
                        ),
                      ),
                    ],
                  ),
                ),
                Expanded(
                  child: ListView(
                    padding: const EdgeInsets.fromLTRB(18, 14, 18, 16),
                    children: [
                      // 职责简报卡
                      Container(
                        padding: const EdgeInsets.fromLTRB(14, 11, 14, 11),
                        decoration: ShapeDecoration(
                          color: const Color(0xCCEFF3FA),
                          shape: RoundedSuperellipseBorder(
                            borderRadius: BorderRadius.circular(14),
                            side: BorderSide(color: s.edge),
                          ),
                        ),
                        child: Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            StoneCharm(
                              style: sub.charm,
                              tone: sub.tone,
                              size: 28,
                              status: sub.status,
                              ephemeral: isEphemeral,
                              seed: _seedForId(sub.id),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    tr('当前动作：{currentAction}', {'currentAction': sub.currentAction}),
                                    style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: s.ink),
                                  ),
                                  const SizedBox(height: 3),
                                  Text(
                                    sub.specialty,
                                    style: TextStyle(fontSize: 12, color: s.inkSecondary, height: 1.45),
                                  ),
                                ],
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: 12),

                      // duskbot ActivityRun 风格：平时收起为安静摘要行，点开看全部工具调用细节
                      if (toolSteps.isNotEmpty) ...[
                        _ActivityAccordion(
                          toggleKey: ValueKey('subagent-activity-toggle-${sub.id}'),
                          steps: toolSteps,
                          expanded: _activityExpanded,
                          onToggle: () => setState(() => _activityExpanded = !_activityExpanded),
                        ),
                        const SizedBox(height: 12),
                      ],

                      // 阶段汇报 & 人类隔离插话记录
                      for (final step in streamSteps)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 10),
                          child: step.kind == SubAgentStepKind.humanSteer
                              ? _HumanSteerBubble(step: step)
                              : _WorkerReportCard(sub: sub, step: step),
                        ),
                    ],
                  ),
                ),

                // 底部人类隔离插话纠偏输入框
                Padding(
                  padding: const EdgeInsets.fromLTRB(14, 4, 14, 14),
                  child: Container(
                    padding: const EdgeInsets.fromLTRB(12, 6, 8, 6),
                    decoration: ShapeDecoration(
                      color: s.composer,
                      shape: RoundedSuperellipseBorder(
                        borderRadius: BorderRadius.circular(16),
                        side: BorderSide(color: s.composerRing),
                      ),
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: TextField(
                            key: const ValueKey('subagent-steer-input'),
                            controller: _steerCtrl,
                            onSubmitted: (_) => _sendSteer(),
                            style: TextStyle(fontSize: 13, color: s.ink),
                            decoration: InputDecoration(
                              hintText: tr('直接向「{subName}」插话纠偏或补充约束…', {'subName': sub.name}),
                              hintStyle: TextStyle(fontSize: 13, color: s.inkTertiary),
                              filled: false,
                              isDense: true,
                              border: InputBorder.none,
                              enabledBorder: InputBorder.none,
                              focusedBorder: InputBorder.none,
                              contentPadding: const EdgeInsets.symmetric(vertical: 6),
                            ),
                          ),
                        ),
                        const SizedBox(width: 6),
                        Tooltip(
                          message: tr('发送隔离纠偏指令'),
                          child: Material(
                            color: s.bubbleUser,
                            shape: const CircleBorder(),
                            child: InkWell(
                              key: const ValueKey('subagent-steer-send'),
                              customBorder: const CircleBorder(),
                              onTap: _sendSteer,
                              child: SizedBox.square(
                                dimension: 28,
                                child: Icon(Icons.arrow_upward_rounded, size: 16, color: s.bubbleUserInk),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),

        // 右栏（296px）：三页 Inspector（概况 / 在做什么 / 高级）
        if (widget.detailOpen)
          SizedBox(
            width: 296,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SheetDragRegion(
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(10, FrostedSheet.innerInset, 12, 0),
                    child: SizedBox(
                      height: 42,
                      child: Center(
                        child: GlassSegmentedControl<_SubDetailTab>(
                          value: _tab,
                          onChanged: (t) => setState(() => _tab = t),
                          items: [
                            for (final t in _SubDetailTab.values)
                              (value: t, label: t.label, key: ValueKey('subagent-tab-${t.name}')),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(height: 2),
                Expanded(
                  child: switch (_tab) {
                    _SubDetailTab.overview => _SubOverviewTab(
                      sub: sub,
                      parentBody: parent,
                      onBackToLead: widget.onBackToLead,
                    ),
                    _SubDetailTab.doing => _SubDoingTab(sub: sub),
                    _SubDetailTab.advanced => _SubAdvancedTab(sub: sub, parentBody: parent),
                  },
                ),
              ],
            ),
          ),
      ],
    );
  }
}

class _ActivityAccordion extends StatelessWidget {
  const _ActivityAccordion({
    required this.toggleKey,
    required this.steps,
    required this.expanded,
    required this.onToggle,
  });

  final Key toggleKey;
  final List<SubAgentStep> steps;
  final bool expanded;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    final latest = steps.last;
    return Container(
      decoration: ShapeDecoration(
        color: const Color(0xADEEF2F9),
        shape: RoundedSuperellipseBorder(
          borderRadius: BorderRadius.circular(13),
          side: BorderSide(color: s.edge, width: 0.7),
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ClipRSuperellipse(
            borderRadius: BorderRadius.circular(13),
            child: InkWell(
              key: toggleKey,
              onTap: onToggle,
              hoverColor: s.raisedHover,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                child: Row(
                  children: [
                    Icon(Icons.auto_awesome_motion_rounded, size: 14.5, color: s.inkSecondary),
                    const SizedBox(width: 7),
                    Expanded(
                      child: Text(
                        tr('已执行 {stepsCount} 步工具动作 · {title}', {'stepsCount': steps.length, 'title': latest.title}),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 12, fontWeight: FontWeight.w500, color: s.inkSecondary),
                      ),
                    ),
                    Icon(
                      expanded ? Icons.expand_less_rounded : Icons.expand_more_rounded,
                      size: 17,
                      color: s.inkTertiary,
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (expanded) ...[
            Divider(height: 1, thickness: 0.5, color: s.edge),
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 10),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (var i = 0; i < steps.length; i++)
                    Padding(
                      padding: EdgeInsets.only(bottom: i == steps.length - 1 ? 0 : 8),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Padding(
                            padding: const EdgeInsets.only(top: 4),
                            child: Container(
                              width: 5.5,
                              height: 5.5,
                              decoration: BoxDecoration(
                                color: steps[i].completed ? const Color(0xFF1A9E38) : s.warning,
                                shape: BoxShape.circle,
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Row(
                                  children: [
                                    Expanded(
                                      child: Text(
                                        steps[i].title,
                                        style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: s.ink),
                                      ),
                                    ),
                                    Text(
                                      formatTime(steps[i].atMs),
                                      style: TextStyle(fontSize: 10.5, color: s.inkTertiary),
                                    ),
                                  ],
                                ),
                                const SizedBox(height: 2),
                                Text(
                                  steps[i].detail,
                                  style: TextStyle(fontSize: 11.5, color: s.inkSecondary, height: 1.4),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                ],
              ),
            ),
          ],
        ],
      ),
    );
  }
}

class _HumanSteerBubble extends StatelessWidget {
  const _HumanSteerBubble({required this.step});

  final SubAgentStep step;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return Align(
      alignment: Alignment.centerRight,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Container(
          padding: const EdgeInsets.fromLTRB(13, 9, 13, 9),
          decoration: ShapeDecoration(
            color: s.bubbleUser,
            shape: RoundedSuperellipseBorder(borderRadius: BorderRadius.circular(15)),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Text(
                tr('人工插话纠偏 · {time}', {'time': formatTime(step.atMs)}),
                style: TextStyle(fontSize: 10, color: s.bubbleUserInk.withValues(alpha: 0.68)),
              ),
              const SizedBox(height: 3),
              Text(step.detail, style: TextStyle(fontSize: 13, color: s.bubbleUserInk, height: 1.42)),
            ],
          ),
        ),
      ),
    );
  }
}

class _WorkerReportCard extends StatelessWidget {
  const _WorkerReportCard({required this.sub, required this.step});

  final SubAgentRecord sub;
  final SubAgentStep step;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return Align(
      alignment: Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: Container(
          padding: const EdgeInsets.fromLTRB(13, 10, 13, 10),
          decoration: ShapeDecoration(
            color: const Color(0xE8FFFFFF),
            shape: RoundedSuperellipseBorder(
              borderRadius: BorderRadius.circular(15),
              side: BorderSide(color: s.edge),
            ),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  StoneCharm(
                    style: sub.charm,
                    tone: sub.tone,
                    size: 16,
                    status: sub.status,
                    ephemeral: sub.lifecycle == SubAgentLifecycle.ephemeral,
                    seed: _seedForId(sub.id),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: Text(
                      step.title,
                      style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: s.ink),
                    ),
                  ),
                  Text(formatTime(step.atMs), style: TextStyle(fontSize: 10.5, color: s.inkTertiary)),
                ],
              ),
              const SizedBox(height: 4),
              Text(step.detail, style: TextStyle(fontSize: 12.5, color: s.inkSecondary, height: 1.48)),
            ],
          ),
        ),
      ),
    );
  }
}

class _SubOverviewTab extends StatelessWidget {
  const _SubOverviewTab({required this.sub, required this.parentBody, required this.onBackToLead});

  final SubAgentRecord sub;
  final BotBody parentBody;
  final VoidCallback onBackToLead;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    final isEphemeral = sub.lifecycle == SubAgentLifecycle.ephemeral;

    return ListView(
      padding: const EdgeInsets.fromLTRB(10, 4, 12, 12),
      children: [
        GlassInspectorCard(
          child: Row(
            children: [
              Container(
                width: 58,
                height: 58,
                decoration: ShapeDecoration(
                  gradient: const RadialGradient(colors: [Color(0xFF284688), Color(0xFF122148)]),
                  shape: RoundedSuperellipseBorder(borderRadius: BorderRadius.circular(14)),
                ),
                child: Center(
                  child: StoneCharm(
                    style: sub.charm,
                    tone: sub.tone,
                    size: 46,
                    status: sub.status,
                    ephemeral: isEphemeral,
                    highlighted: true,
                    seed: _seedForId(sub.id),
                  ),
                ),
              ),
              const SizedBox(width: 11),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      sub.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: 13.5, fontWeight: FontWeight.w600, color: s.ink),
                    ),
                    const SizedBox(height: 2),
                    InkWell(
                      onTap: onBackToLead,
                      child: Text(
                        tr('所属组长：{agentName} →', {'agentName': parentBody.agent.name}),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 11.5, color: s.accent, fontWeight: FontWeight.w500),
                      ),
                    ),
                    const SizedBox(height: 3),
                    Text(
                      sub.currentAction,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: 11, color: s.inkTertiary),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
        GlassInspectorCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                tr('石雕卫星形态'),
                style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: s.inkTertiary, letterSpacing: 0.3),
              ),
              const SizedBox(height: 8),
              Row(
                children: [
                  for (var i = 0; i < StoneCharmStyle.values.length; i++) ...[
                    if (i > 0) const SizedBox(width: 6),
                    Expanded(
                      child: _CharmOptionTile(
                        key: ValueKey('subagent-inspector-charm-${StoneCharmStyle.values[i].name}'),
                        style: StoneCharmStyle.values[i],
                        tone: sub.tone,
                        selected: sub.charm == StoneCharmStyle.values[i],
                        onTap: () =>
                            state.updateSubAgent(sub.id, (cur) => cur.copyWith(charm: StoneCharmStyle.values[i])),
                      ),
                    ),
                  ],
                ],
              ),
              const SizedBox(height: 8),
              _CharmTonePicker(
                keyPrefix: 'subagent-inspector-tone',
                tone: sub.tone,
                onChanged: (t) => state.updateSubAgent(sub.id, (cur) => cur.copyWith(tone: t)),
              ),
              const SizedBox(height: 10),
              Text(
                tr('生命周期编配'),
                style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: s.inkTertiary, letterSpacing: 0.3),
              ),
              const SizedBox(height: 6),
              Row(
                children: [
                  Expanded(
                    child: _LifecycleChoiceCard(
                      key: const ValueKey('subagent-inspector-lifecycle-persistent'),
                      title: tr('常驻小兵'),
                      subtitle: tr('长期伴飞待命'),
                      selected: sub.lifecycle == SubAgentLifecycle.persistent,
                      onTap: () =>
                          state.updateSubAgent(sub.id, (cur) => cur.copyWith(lifecycle: SubAgentLifecycle.persistent)),
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _LifecycleChoiceCard(
                      key: const ValueKey('subagent-inspector-lifecycle-ephemeral'),
                      title: tr('临时任务兵'),
                      subtitle: tr('轻透分身可收起'),
                      selected: sub.lifecycle == SubAgentLifecycle.ephemeral,
                      onTap: () =>
                          state.updateSubAgent(sub.id, (cur) => cur.copyWith(lifecycle: SubAgentLifecycle.ephemeral)),
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
        GlassInspectorCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _subKv(s, tr('运行状态'), sub.status.label),
              // 主机按员工记了账（D-53）就用真值，否则照旧显示本地估算。
              if (AppScope.of(context).agentSpend(sub.id) case final spent?) ...[
                _subKv(s, tr('今天用的 Token'), '${spent.tokens.promptTokens + spent.tokens.completionTokens}'),
                _subKv(s, tr('今天花费'), usd(spent.usd)),
              ] else
                _subKv(s, tr('本轮估算 Token'), sub.tokenEstimate > 0 ? '${sub.tokenEstimate}' : '0'),
              _subKv(s, tr('预算归属'), sub.inheritParentBudget ? tr('共享组长日预算') : tr('独立预算')),
              _subKv(s, tr('容错隔离'), tr('单兵独立（不拖垮同组）')),
            ],
          ),
        ),
      ],
    );
  }
}

class _SubDoingTab extends StatelessWidget {
  const _SubDoingTab({required this.sub});

  final SubAgentRecord sub;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return ListView(
      padding: const EdgeInsets.fromLTRB(10, 4, 12, 12),
      children: [
        GlassInspectorCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _subKv(s, tr('状态'), sub.status.label),
              _subKv(s, tr('当前动作'), sub.currentAction),
              _subKv(s, tr('累计记录'), tr('{stepsCount} 条', {'stepsCount': sub.steps.length})),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 6, 2, 5),
          child: Text(
            tr('完整隔离执行轨迹'),
            style: TextStyle(fontSize: 11, color: s.inkTertiary, fontWeight: FontWeight.w600, letterSpacing: 0.3),
          ),
        ),
        GlassInspectorCard(
          child: sub.steps.isEmpty
              ? Text(tr('暂无执行步骤。'), style: TextStyle(fontSize: 12, color: s.inkTertiary))
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (var i = 0; i < sub.steps.length; i++)
                      Padding(
                        padding: EdgeInsets.only(bottom: i == sub.steps.length - 1 ? 0 : 10),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              children: [
                                Container(
                                  padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                                  decoration: BoxDecoration(
                                    color: s.inkTertiary.withValues(alpha: 0.12),
                                    borderRadius: BorderRadius.circular(5),
                                  ),
                                  child: Text(
                                    switch (sub.steps[i].kind) {
                                      SubAgentStepKind.tool => tr('工具'),
                                      SubAgentStepKind.report => tr('汇报'),
                                      SubAgentStepKind.humanSteer => tr('纠偏'),
                                    },
                                    style: TextStyle(fontSize: 9.5, fontWeight: FontWeight.w600, color: s.inkSecondary),
                                  ),
                                ),
                                const SizedBox(width: 6),
                                Expanded(
                                  child: Text(
                                    sub.steps[i].title,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: s.ink),
                                  ),
                                ),
                                Text(
                                  formatTime(sub.steps[i].atMs),
                                  style: TextStyle(fontSize: 10.5, color: s.inkTertiary),
                                ),
                              ],
                            ),
                            const SizedBox(height: 3),
                            Text(
                              sub.steps[i].detail,
                              style: TextStyle(fontSize: 11.5, color: s.inkSecondary, height: 1.42),
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}

class _SubAdvancedTab extends StatelessWidget {
  const _SubAdvancedTab({required this.sub, required this.parentBody});

  final SubAgentRecord sub;
  final BotBody parentBody;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    return ListView(
      padding: const EdgeInsets.fromLTRB(10, 4, 12, 12),
      children: [
        GlassInspectorCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _subKv(s, tr('小兵 ID'), sub.id),
              _subKv(s, tr('所属组长'), parentBody.agent.name),
              _subKv(s, tr('模型'), sub.model ?? tr('继承组长模型')),
              _subKv(s, tr('材质配色'), sub.tone.label),
              _subKv(s, tr('石雕 Wire 标识'), '${sub.charm.wireId} · ${sub.tone.wireId}'),
            ],
          ),
        ),
        GlassInspectorCard(
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      tr('沙箱工具权限'),
                      style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: s.ink),
                    ),
                    const SizedBox(height: 2),
                    Text(tr('允许在隔离环境中调用工具'), style: TextStyle(fontSize: 11, color: s.inkTertiary)),
                  ],
                ),
              ),
              Switch(
                key: const ValueKey('subagent-tools-switch'),
                value: sub.tools,
                onChanged: (v) => state.updateSubAgent(sub.id, (cur) => cur.copyWith(tools: v)),
              ),
            ],
          ),
        ),
        GlassInspectorCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                tr('职责与隔离指令'),
                style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: s.inkTertiary, letterSpacing: 0.3),
              ),
              const SizedBox(height: 5),
              SelectableText(sub.specialty, style: TextStyle(fontSize: 12, color: s.inkSecondary, height: 1.5)),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(6, 4, 6, 4),
          child: Text(
            tr(
              '预算与重要度传导：缩放组长行星「{agentName}」的重要度时，后续后端调度将把并发与预算顺位一并传导至其麾下小兵。\n当前为前端本地闭环（预留 spawn_sub_agent / steer_sub_agent / RuntimeEvent::SubAgent*）。',
              {'agentName': parentBody.agent.name},
            ),
            style: TextStyle(fontSize: 11, color: s.inkTertiary, height: 1.5),
          ),
        ),
      ],
    );
  }
}

Widget _subKv(Shell s, String k, String v) => Padding(
  padding: const EdgeInsets.symmetric(vertical: 3),
  child: Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(k, style: TextStyle(fontSize: 12, color: s.ink)),
      const SizedBox(width: 10),
      Expanded(
        child: Text(
          v,
          textAlign: TextAlign.right,
          style: TextStyle(
            fontSize: 12,
            color: s.inkSecondary,
            fontWeight: FontWeight.w500,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ),
    ],
  ),
);

/// 小兵建、删要发给主机时（m2-spec D-50），主机拒绝了就弹一条提示；本机的样子已经退回去。
void _reportSyncError(AppState state, ScaffoldMessengerState? messenger) {
  state.lastSubAgentSync?.then((error) {
    if (error == null) return;
    messenger?.showSnackBar(SnackBar(content: Text(tr('主机没接受：{error}', {'error': error}))));
  });
}
