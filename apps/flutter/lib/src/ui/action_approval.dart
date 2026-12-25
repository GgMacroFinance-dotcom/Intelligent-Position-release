// 高危操作审批卡片（m2-spec D-67，issue #230）的共用样式：红色“高危操作”徽章、等宽的工具名和操作详情。
//
// 主机发来的卡片：问题“<员工> 要执行 <工具>，批准吗？”，选项固定 0「批准」、1「拒绝」，没有推荐项；
// `reason` 写要做的操作、参数（最多 1500 字）和时限。员工这一轮停着等，超时按拒绝结掉。
// 左上待办、待办页和对话里的卡片都用这里的部件，免得三处长得不一样。

import 'package:flutter/material.dart';

import '../l10n/l10n.dart';
import '../protocol/models.dart';

/// 高危卡片的警示色（和待办红灯同一个红）。
const actionDanger = Color(0xFFD93025);

/// 高危卡片的浅底。
const actionDangerTint = Color(0x14D93025);

/// 选项 0 是“批准”（D-67 固定）。
bool isApproveOption(Approval a, int i) => a.isActionApproval && i == 0;

/// 卡片顶上的“高危操作”小徽章。
class ActionApprovalBadge extends StatelessWidget {
  const ActionApprovalBadge({super.key, this.compact = false});

  final bool compact;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('action-approval-badge'),
      padding: EdgeInsets.symmetric(horizontal: compact ? 6 : 7.5, vertical: compact ? 1.5 : 2.5),
      decoration: BoxDecoration(color: actionDanger, borderRadius: BorderRadius.circular(999)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.warning_amber_rounded, size: compact ? 11 : 12.5, color: Colors.white),
          const SizedBox(width: 3),
          Text(
            tr('高危操作'),
            style: TextStyle(fontSize: compact ? 10 : 11, fontWeight: FontWeight.w700, color: Colors.white),
          ),
        ],
      ),
    );
  }
}

/// 被拦下的工具名，等宽字。
class ActionToolChip extends StatelessWidget {
  const ActionToolChip(this.tool, {super.key});

  final String tool;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('action-approval-tool'),
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
      decoration: BoxDecoration(
        color: actionDangerTint,
        borderRadius: BorderRadius.circular(5),
        border: Border.all(color: actionDanger.withValues(alpha: 0.35), width: 0.6),
      ),
      child: Text(
        tool,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: const TextStyle(
          fontFamily: 'monospace',
          fontFamilyFallback: ['Menlo', 'Consolas', 'Courier New'],
          fontSize: 11.5,
          fontWeight: FontWeight.w600,
          color: actionDanger,
        ),
      ),
    );
  }
}

/// 要做的操作和参数（`reason`）：等宽、浅红底，最多显示 [maxLines] 行，能选中复制。
class ActionDetail extends StatelessWidget {
  const ActionDetail(this.text, {super.key, this.maxLines = 8, this.ink});

  final String text;
  final int maxLines;
  final Color? ink;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('action-approval-detail'),
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 7),
      decoration: BoxDecoration(
        color: actionDangerTint,
        borderRadius: BorderRadius.circular(8),
        border: Border(left: BorderSide(color: actionDanger.withValues(alpha: 0.7), width: 2.5)),
      ),
      child: SelectableText(
        text,
        maxLines: maxLines,
        minLines: 1,
        style: TextStyle(
          fontFamily: 'monospace',
          fontFamilyFallback: const ['Menlo', 'Consolas', 'Courier New'],
          fontSize: 11.5,
          height: 1.4,
          color: ink ?? Theme.of(context).colorScheme.onSurface,
        ),
      ),
    );
  }
}

/// 高危卡片放在前面：员工这一轮停着等，超时会自动拒绝。其余保持原来的次序。
List<Approval> actionApprovalsFirst(Iterable<Approval> list) => [
  ...list.where((a) => a.isActionApproval),
  ...list.where((a) => !a.isActionApproval),
];
