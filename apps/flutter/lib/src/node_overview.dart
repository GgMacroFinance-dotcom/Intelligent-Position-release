// 多节点总览（D-68）。每次打开或刷新只发三条跨节点只读请求，不更改当前节点。
import 'protocol/client.dart';
import 'protocol/models.dart' show SpendToday;
import 'protocol/wire.dart' as w;

const _approvalLimit = 200;
const _taskLimit = 500;

class NodeMetrics {
  const NodeMetrics({
    this.pending,
    this.open,
    this.blocked,
    this.usd,
    this.morePending = false,
    this.moreTasks = false,
  });

  final int? pending;
  final int? open;
  final int? blocked;
  final double? usd;
  final bool morePending;
  final bool moreTasks;

  bool get incomplete => pending == null || open == null || blocked == null || usd == null;

  /// 合计只计成功的字段。部分节点没回时由界面标明“部分数据”，全没回时仍显示横线。
  static NodeMetrics sum(List<NodeMetrics> rows) {
    T? total<T extends num>(T? Function(NodeMetrics) read) {
      final values = rows.map(read).nonNulls;
      return values.isEmpty ? null : values.reduce((a, b) => (a + b) as T);
    }

    return NodeMetrics(
      pending: total((r) => r.pending),
      open: total((r) => r.open),
      blocked: total((r) => r.blocked),
      usd: total((r) => r.usd),
      morePending: rows.any((r) => r.morePending),
      moreTasks: rows.any((r) => r.moreTasks),
    );
  }
}

Future<Map<String, NodeMetrics>> loadNodeOverview(IpClient client) async {
  Future<Map<String, Object?>> query(Map<String, Object?> request) async {
    final data = <String, Object?>{};
    try {
      final replies = await client.request({...request, 'node': '*'});
      if (replies is! List) return data;
      for (final raw in replies) {
        if (raw is! Map<String, Object?> || raw['node'] is! String || raw['ok'] != true) continue;
        final reply = w.NodeReply.fromJson(raw);
        data[reply.node] = reply.data;
      }
    } on RequestError {
      // 总控过旧、超时或权限不足。其余两类数据仍可用。
    }
    return data;
  }

  final [approvals, tasks, spend] = await Future.wait([
    query(const w.RequestListApprovals(pendingOnly: true, limit: _approvalLimit).toJson()),
    query(const w.RequestListTasks(openOnly: true, limit: _taskLimit).toJson()),
    query(const w.RequestSpendToday().toJson()),
  ]);
  final rows = <String, NodeMetrics>{};
  for (final id in {...approvals.keys, ...tasks.keys, ...spend.keys}) {
    final a = approvals[id];
    final t = tasks[id];
    final s = spend[id];
    double? usd;
    if (s is Map<String, Object?>) {
      try {
        usd = SpendToday.fromJson(s).totalUsd;
      } on TypeError {
        // 某个节点的费用回复缺字段，不丢弃其他节点或其他指标。
      }
    }
    rows[id] = NodeMetrics(
      pending: a is List ? a.length : null,
      open: t is List ? t.length : null,
      blocked: t is List ? t.where((task) => task is Map && task['status'] == 'blocked').length : null,
      usd: usd,
      morePending: a is List && a.length >= _approvalLimit,
      moreTasks: t is List && t.length >= _taskLimit,
    );
  }
  return rows;
}
