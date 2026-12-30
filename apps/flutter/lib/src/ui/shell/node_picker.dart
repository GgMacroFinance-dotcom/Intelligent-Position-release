// 多节点（m2-spec D-68，多节点第 4 步）：选正在看哪个节点。
//
// 连的是总控、而且不止总控自己时才有。换节点后员工、对话、任务都换成那个节点的，新建的 Bot 也建在那里。

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import '../../protocol/models.dart' show kLocalNode;
import '../../protocol/wire.dart' as w;
import '../common.dart';
import 'node_overview.dart';

enum _MenuAction { overview }

/// 节点的显示名：不在线的写明状态。
String nodeLabel(w.NodeInfo n) => switch (n.state) {
  w.NodeState.online => n.name,
  w.NodeState.offline => tr('{name}（离线）', {'name': n.name}),
  w.NodeState.incompatible => tr('{name}（版本不兼容）', {'name': n.name}),
  w.NodeState.unknown => n.name,
};

/// 节点下拉框。没有别的节点时什么都不画。
class NodePicker extends StatelessWidget {
  const NodePicker({super.key, this.textStyle});

  final TextStyle? textStyle;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    if (!state.hasNodes) return const SizedBox.shrink();
    final here = state.node ?? kLocalNode;
    final known = state.nodes.any((n) => n.id == here);
    return DropdownButton<String>(
      key: const ValueKey('node-picker'),
      value: here,
      isDense: true,
      isExpanded: true,
      underline: const SizedBox.shrink(),
      style: DefaultTextStyle.of(context).style.merge(textStyle),
      // 收起时只占一行，菜单里仍能读到完整的节点名和状态。
      selectedItemBuilder: (context) => [
        for (final n in state.nodes) Text(nodeLabel(n), maxLines: 1, overflow: TextOverflow.ellipsis),
        if (!known) Text(tr('{name}（没有这个节点）', {'name': here}), maxLines: 1, overflow: TextOverflow.ellipsis),
      ],
      items: [
        for (final n in state.nodes) DropdownMenuItem(value: n.id, child: Text(nodeLabel(n))),
        // 正在看的节点不在列表里了（被吊销了）：也列出来，免得看上去在别的节点上。
        if (!known) DropdownMenuItem(value: here, child: Text(tr('{name}（没有这个节点）', {'name': here}))),
      ],
      onChanged: (id) {
        if (id != null) AppScope.read(context).switchNode(id);
      },
    );
  }
}

/// 节点状态的颜色：在线绿、离线灰、版本不兼容橙。
Color nodeStateColor(w.NodeState s) => switch (s) {
  w.NodeState.online => const Color(0xFF28C840),
  w.NodeState.offline => const Color(0xFF8E8E93),
  w.NodeState.incompatible => const Color(0xFFF5A623),
  w.NodeState.unknown => const Color(0xFF8E8E93),
};

/// 在 [context] 那个控件上方弹出节点列表，选了就换过去（#229：天穹主舞台上的节点胶囊用）。
Future<void> showNodeMenu(BuildContext context) async {
  final state = AppScope.read(context);
  state.clearNodeNotice();
  if (!state.hasNodes || !state.connected) return;
  final box = context.findRenderObject() as RenderBox?;
  if (box == null) return;
  final topLeft = box.localToGlobal(Offset.zero);
  final here = state.node ?? kLocalNode;
  final client = state.client;
  final picked = await showMenu<Object>(
    context: context,
    // 胶囊在屏幕底部，菜单往上开。
    position: RelativeRect.fromLTRB(topLeft.dx, topLeft.dy - 8, topLeft.dx + box.size.width, topLeft.dy),
    items: [
      PopupMenuItem(
        key: const ValueKey('node-menu-overview'),
        value: _MenuAction.overview,
        child: Row(
          children: [const Icon(Icons.dashboard_outlined, size: 17), const SizedBox(width: 8), Text(tr('全部节点'))],
        ),
      ),
      const PopupMenuDivider(),
      for (final n in state.nodes)
        PopupMenuItem<Object>(
          key: ValueKey('node-menu-${n.id}'),
          value: n.id,
          child: Row(
            children: [
              Container(
                width: 7,
                height: 7,
                decoration: BoxDecoration(color: nodeStateColor(n.state), shape: BoxShape.circle),
              ),
              const SizedBox(width: 8),
              Expanded(child: Text(nodeLabel(n), overflow: TextOverflow.ellipsis)),
              if (n.id == here) const Icon(Icons.check, size: 16),
            ],
          ),
        ),
    ],
  );
  if (!context.mounted || !state.connected || state.client != client) return;
  if (picked == _MenuAction.overview) {
    await showNodeOverview(context);
  } else if (picked is String && state.nodes.any((n) => n.id == picked)) {
    await state.switchNode(picked);
  }
}
