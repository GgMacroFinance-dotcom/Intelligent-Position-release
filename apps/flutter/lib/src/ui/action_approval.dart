// 高危操作审批卡片（m2-spec D-67，issue #230）的共用样式：红色“高危操作”徽章、等宽的工具名和操作详情。
//
// 主机发来的卡片：问题“<员工> 要执行 <工具>，批准吗？”，选项固定 0「批准」、1「拒绝」，没有推荐项；
// `reason` 写要做的操作、参数和时限（桌面版的 shell 是整条命令，别的最多 1500 字）。员工这一轮停着等，超时按拒绝结掉。
// 左上待办、待办页和对话里的卡片都用这里的部件，免得三处长得不一样。

import 'dart:math' as math;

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

/// 把一张审批卡片包起来：高危卡片的操作（`reason`）没显示全时先收着，点了“展开全文”才能批准
/// （docs/ip/desktop.md 6.2：没看全的命令不能直接批准）。
///
/// [builder] 拿到的 `detail` 是操作详情，不是高危卡片或没写内容时为 null；`canApprove` 为假时“批准”要停用，
/// “拒绝”不受影响。
class ActionReview extends StatefulWidget {
  const ActionReview({super.key, required this.approval, required this.builder, this.ink});

  final Approval approval;
  final Color? ink;
  final Widget Function(BuildContext context, Widget? detail, bool canApprove) builder;

  @override
  State<ActionReview> createState() => _ActionReviewState();
}

class _ActionReviewState extends State<ActionReview> {
  /// 收着时最多显示几行。内核写的说明占三四行，短命令要能直接看全。
  static const _maxLines = 12;

  bool _expanded = false;

  @override
  void didUpdateWidget(ActionReview old) {
    super.didUpdateWidget(old);
    // 列表挪动时这里可能换成了另一张卡片：上一张展开过不算数。
    if (old.approval.id != widget.approval.id || old.approval.reason != widget.approval.reason) _expanded = false;
  }

  @override
  Widget build(BuildContext context) {
    final a = widget.approval;
    if (!a.isActionApproval || a.reason.isEmpty) return widget.builder(context, null, true);
    return LayoutBuilder(
      builder: (context, constraints) {
        final full = _expanded || ActionDetail.fits(context, a.reason, constraints.maxWidth, _maxLines);
        return widget.builder(
          context,
          ActionDetail(
            a.reason,
            // 看全了才不限行数：量得有偏差时也不会出现“能批准但没显示全”。
            maxLines: full ? null : _maxLines,
            ink: widget.ink,
            onExpand: () => setState(() => _expanded = true),
          ),
          full,
        );
      },
    );
  }
}

/// 要做的操作和参数（`reason`）：等宽、浅红底，能选中复制。[maxLines] 为 null 时全部显示，否则底下有“展开全文”。
class ActionDetail extends StatelessWidget {
  const ActionDetail(this.text, {super.key, required this.maxLines, required this.onExpand, this.ink});

  final String text;
  final int? maxLines;
  final VoidCallback onExpand;
  final Color? ink;

  static const _padding = EdgeInsets.symmetric(horizontal: 9, vertical: 7);
  static const _barWidth = 2.5;
  static const _style = TextStyle(
    fontFamily: 'monospace',
    fontFamilyFallback: ['Menlo', 'Consolas', 'Courier New'],
    fontSize: 11.5,
    height: 1.4,
  );

  /// [text] 在 [width] 宽的卡片里排得进 [maxLines] 行。
  static bool fits(BuildContext context, String text, double width, int maxLines) {
    final painter = TextPainter(
      text: TextSpan(
        text: text,
        style: DefaultTextStyle.of(context).style
            .merge(_style)
            .merge(MediaQuery.boldTextOf(context) ? const TextStyle(fontWeight: FontWeight.bold) : null),
      ),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
      maxLines: maxLines,
    );
    // 可选中的文字给光标留了几个像素，量的时候也扣掉。
    painter.layout(maxWidth: math.max(0, width - _padding.horizontal - _barWidth - 4));
    final fits = !painter.didExceedMaxLines;
    painter.dispose();
    return fits;
  }

  @override
  Widget build(BuildContext context) {
    final max = maxLines;
    return Container(
      key: const ValueKey('action-approval-detail'),
      width: double.infinity,
      padding: _padding,
      decoration: BoxDecoration(
        color: actionDangerTint,
        borderRadius: BorderRadius.circular(8),
        border: Border(
          left: BorderSide(color: actionDanger.withValues(alpha: 0.7), width: _barWidth),
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SelectableText(
            text,
            maxLines: max,
            minLines: max == null ? null : 1,
            style: _style.copyWith(color: ink ?? Theme.of(context).colorScheme.onSurface),
          ),
          if (max != null) ...[
            const SizedBox(height: 6),
            Text(
              tr('没有显示完，看过全文才能批准'),
              style: const TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: actionDanger),
            ),
            TextButton(
              key: const ValueKey('action-approval-expand'),
              style: TextButton.styleFrom(
                foregroundColor: actionDanger,
                padding: EdgeInsets.zero,
                minimumSize: const Size(0, 32),
              ),
              onPressed: onExpand,
              child: Text(tr('展开全文')),
            ),
          ],
        ],
      ),
    );
  }
}

/// 高危卡片放在前面：员工这一轮停着等，超时会自动拒绝。其余保持原来的次序。
List<Approval> actionApprovalsFirst(Iterable<Approval> list) => [
  ...list.where((a) => a.isActionApproval),
  ...list.where((a) => !a.isActionApproval),
];
