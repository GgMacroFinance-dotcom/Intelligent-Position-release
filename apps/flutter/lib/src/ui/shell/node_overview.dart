import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import '../../node_overview.dart';
import '../../protocol/client.dart';
import '../../protocol/models.dart' show kLocalNode;
import '../../protocol/wire.dart' as w;
import '../common.dart';
import 'tokens.dart';

/// 多节点时才有。选中节点后再关掉浮层，避免把旧主机的选择用在新连接上。
Future<void> showNodeOverview(BuildContext context, {String? notice}) async {
  final state = AppScope.read(context);
  if (!state.hasNodes || !state.connected) return;
  final client = state.client;
  final picked = await showDialog<String>(
    context: context,
    builder: (_) => _NodeOverview(client: client, notice: notice),
  );
  if (picked == null || !context.mounted || !state.connected || state.client != client) return;
  if (state.nodes.any((n) => n.id == picked && n.state == w.NodeState.online)) {
    await state.switchNode(picked);
  }
}

class _NodeOverview extends StatefulWidget {
  const _NodeOverview({required this.client, this.notice});

  final IpClient client;
  final String? notice;

  @override
  State<_NodeOverview> createState() => _NodeOverviewState();
}

class _NodeOverviewState extends State<_NodeOverview> {
  late Future<Map<String, NodeMetrics>> _request = loadNodeOverview(widget.client);

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final shell = Shell.of(context);
    final sameHost = state.connected && state.client == widget.client;
    final nodes = sameHost ? state.nodes : const <w.NodeInfo>[];
    final here = state.node ?? kLocalNode;
    return Dialog(
      key: const ValueKey('node-overview'),
      insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 28),
      backgroundColor: shell.panel,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(24),
        side: BorderSide(color: shell.hairline),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 540, maxHeight: 620),
        child: FutureBuilder<Map<String, NodeMetrics>>(
          future: _request,
          builder: (context, snapshot) {
            final loading = snapshot.connectionState != ConnectionState.done;
            final data = snapshot.data ?? const <String, NodeMetrics>{};
            final rows = [
              for (final n in nodes)
                if (n.state == w.NodeState.online && !loading)
                  data[n.id] ?? const NodeMetrics()
                else
                  const NodeMetrics(),
            ];
            return Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(20, 10, 8, 4),
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          tr('全部节点'),
                          style: TextStyle(color: shell.ink, fontSize: 17, fontWeight: FontWeight.w600),
                        ),
                      ),
                      IconButton(
                        key: const ValueKey('node-overview-refresh'),
                        tooltip: tr('刷新'),
                        icon: const Icon(Icons.refresh_rounded),
                        onPressed: loading || !sameHost || !state.hasNodes
                            ? null
                            : () {
                                final next = loadNodeOverview(widget.client);
                                setState(() {
                                  _request = next;
                                });
                              },
                      ),
                      IconButton(
                        key: const ValueKey('node-overview-close'),
                        tooltip: tr('关闭'),
                        icon: const Icon(Icons.close_rounded),
                        onPressed: () => Navigator.pop(context),
                      ),
                    ],
                  ),
                ),
                if (loading) const LinearProgressIndicator(minHeight: 2),
                Flexible(
                  child: ListView(
                    shrinkWrap: true,
                    padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
                    children: [
                      if (!sameHost)
                        Text(tr('连接已变化，请重新打开节点总览'))
                      else ...[
                        if (widget.notice != null) Text(widget.notice!, style: TextStyle(color: shell.warning)),
                        if (!loading && rows.any((r) => r.incomplete))
                          Text(tr('仅合计已返回的数据，缺失项显示为横线'), style: TextStyle(color: shell.inkSecondary, fontSize: 12)),
                        if (rows.isNotEmpty) Text(tr('合计'), style: TextStyle(color: shell.inkSecondary, fontSize: 12)),
                        if (rows.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.symmetric(vertical: 12, horizontal: 8),
                            child: _Figures(
                              key: const ValueKey('node-total'),
                              row: NodeMetrics.sum(rows),
                              labels: true,
                            ),
                          ),
                        for (final (i, n) in nodes.indexed) _NodeCard(node: n, current: n.id == here, row: rows[i]),
                      ],
                    ],
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _Figures extends StatelessWidget {
  const _Figures({super.key, required this.row, this.labels = false});
  final NodeMetrics row;
  final bool labels;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    String count(int? n, bool capped) => n == null ? '—' : '${capped ? '≥' : ''}$n';
    Widget field(String label, String value, {bool warning = false}) => Expanded(
      child: Column(
        children: [
          if (labels)
            Text(
              label,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: 11, color: s.inkSecondary),
            ),
          FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(
              value,
              style: TextStyle(
                color: warning ? s.warning : s.ink,
                fontWeight: labels ? FontWeight.w700 : FontWeight.w500,
                fontSize: labels ? 17 : 14,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      ),
    );
    return Row(
      children: [
        field(tr('待审批'), count(row.pending, row.morePending)),
        field(tr('在途任务'), count(row.open, row.moreTasks)),
        field(tr('受阻'), count(row.blocked, row.moreTasks), warning: (row.blocked ?? 0) > 0),
        field(tr('今日花费'), row.usd == null ? '—' : '\$${row.usd!.toStringAsFixed(2)}'),
      ],
    );
  }
}

class _NodeCard extends StatelessWidget {
  const _NodeCard({required this.node, required this.current, required this.row});

  final w.NodeInfo node;
  final bool current;
  final NodeMetrics row;

  @override
  Widget build(BuildContext context) {
    final n = node;
    final s = Shell.of(context);
    final online = n.state == w.NodeState.online;
    final status = switch (n.state) {
      w.NodeState.online => tr('在线'),
      w.NodeState.offline => tr('离线'),
      w.NodeState.incompatible => tr('版本不兼容'),
      w.NodeState.unknown => tr('状态未知'),
    };
    final host = n.status;
    final stale = host != null && DateTime.now().millisecondsSinceEpoch - host.atMs > 60000;
    String percent(num? n) => n == null ? '—' : '${n.round()}%';
    String usage(num? used, num? total) =>
        percent(used == null || total == null || total <= 0 ? null : 100 * used / total);
    final detail = TextStyle(fontSize: 12, color: s.inkSecondary);
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Material(
        color: current ? s.accent.withValues(alpha: .09) : s.card,
        borderRadius: BorderRadius.circular(16),
        child: InkWell(
          key: ValueKey('node-overview-${n.id}'),
          borderRadius: BorderRadius.circular(16),
          onTap: online ? () => Navigator.pop(context, n.id) : null,
          child: Padding(
            padding: const EdgeInsets.all(10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    if (current) Icon(Icons.check_rounded, color: s.accent, size: 18),
                    Expanded(
                      child: Text(
                        n.name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontWeight: FontWeight.w600, color: s.ink),
                      ),
                    ),
                    Text(status, style: detail.copyWith(color: online ? s.accent : s.inkSecondary)),
                    if (online) Icon(Icons.chevron_right_rounded, size: 16, color: s.inkSecondary),
                  ],
                ),
                const SizedBox(height: 8),
                _Figures(row: row),
                const SizedBox(height: 8),
                if (online)
                  Wrap(
                    spacing: 12,
                    runSpacing: 4,
                    children: [
                      Text('CPU ${percent(host?.cpuPercent)}', style: detail),
                      Text('${tr('内存')} ${usage(host?.memUsedBytes, host?.memTotalBytes)}', style: detail),
                      Text('${tr('磁盘')} ${usage(host?.diskUsedBytes, host?.diskTotalBytes)}', style: detail),
                      if (stale) Text(tr('采样已过期'), style: detail.copyWith(color: s.warning)),
                    ],
                  )
                else if (n.lastSeenMs > 0)
                  Text(tr('上次在线 {time}', {'time': formatTime(n.lastSeenMs.toInt())}), style: detail),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
