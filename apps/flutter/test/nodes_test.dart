// 多节点（m2-spec D-68，多节点第 4 步）：连总控时 App 能换节点。跑在假主机上。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/notifications.dart';
import 'package:ip_app/src/protocol/models.dart';

import 'harness.dart';

const _node = 'node_bj';

Map<String, Object?> _info(String id, String name, {bool hub = false, String state = 'online'}) => {
  'id': id,
  'name': name,
  'labels': <Object>[],
  'state': state,
  'is_hub': hub,
  'joined_at_ms': 1,
  'last_seen_ms': 1,
};

Map<String, Object?> _spend(double usd) => {
  'date': '2026-12-14',
  'roles': {'macro': usd},
  'routing_usd': 0.0,
  'tokens': <String, Object?>{},
  'routing_tokens': {'prompt_tokens': 0, 'completion_tokens': 0, 'cached_tokens': 0, 'cache_write_tokens': 0},
};

/// 总控上有一个节点“北京一号”；list_agents 按请求里的 node 回不同的员工。
Harness _hub() {
  final h = Harness();
  h.host.handlers['list_nodes'] = (_) => [_info('local', '总控', hub: true), _info(_node, '北京一号')];
  h.host.handlers['list_agents'] = (req) => req['node'] == _node
      ? [
          {'id': 'bj-1', 'role': 'macro', 'name': '北京研究员'},
        ]
      : [
          {'id': 'macro-1', 'role': 'macro', 'name': '宏观研究员'},
        ];
  return h;
}

void main() {
  test('通知的 payload 带上节点，拆得回来', () {
    const plain = Alert(kind: 'approval', level: 'needs_me', title: 't', body: '', tag: 'x', threadId: 't1', atMs: 1);
    const fromNode = Alert(
      kind: 'approval',
      level: 'needs_me',
      title: 't',
      body: '',
      tag: 'x',
      threadId: 't1',
      atMs: 1,
      node: _node,
    );
    expect(alertPayload(plain), 't1');
    expect(parseAlertPayload(alertPayload(plain)), (null, 't1'));
    expect(parseAlertPayload(alertPayload(fromNode)), (_node, 't1'));
    expect(parseAlertPayload('$_node\n'), (_node, null));
    expect(parseAlertPayload(''), (null, null));
  });

  testWidgets('单台主机、旧主机没有节点切换', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester);
    expect(h.state.nodes, isEmpty, reason: '假主机不认 list_nodes，当单台主机');
    expect(h.state.hasNodes, isFalse);
    expect(h.host.requests.where((r) => r.containsKey('node')), isEmpty, reason: '不带 node');
    await h.stop(tester);
  });

  testWidgets('换到节点：请求带上节点，列表换成节点的', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    expect(h.state.nodes.map((n) => n.name), ['总控', '北京一号']);
    expect(h.state.agents.map((a) => a.id), contains('macro-1'));

    final before = h.host.requests.length;
    await h.state.switchNode(_node);
    await tester.pump(const Duration(seconds: 1));
    expect(h.state.node, _node);
    final after = h.host.requests.skip(before).toList();
    expect(after, isNotEmpty);
    expect(after.every((r) => r['node'] == _node), isTrue, reason: '换节点后的请求都带 node');
    expect(h.state.agents.map((a) => a.id), contains('bj-1'));
    expect(h.state.agents.map((a) => a.id), isNot(contains('macro-1')));
    expect(h.state.nodes, hasLength(2), reason: '节点列表留着');

    // 换回总控：不再带 node。
    final back = h.host.requests.length;
    await h.state.switchNode('local');
    await tester.pump(const Duration(seconds: 1));
    expect(h.state.node, isNull);
    expect(h.host.requests.skip(back).where((r) => r.containsKey('node')), isEmpty);
    await h.stop(tester);
  });

  testWidgets('事件只收正在看的节点的', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);

    // 看着总控时，节点的事件不算。
    h.host.last.push({
      'type': 'event',
      'seq': ++h.host.seq,
      'node': _node,
      'event': {'type': 'spend_changed', 'spend': _spend(9)},
    });
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.spend?.roles['macro'], isNot(9));
    h.host.event({'type': 'spend_changed', 'spend': _spend(1)});
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.spend?.roles['macro'], 1);

    await h.state.switchNode(_node);
    await tester.pump(const Duration(seconds: 1));
    // 看着节点时，总控自己的事件不算，节点的算。
    h.host.event({'type': 'spend_changed', 'spend': _spend(2)});
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.spend?.roles['macro'], isNot(2));
    h.host.last.push({
      'type': 'event',
      'seq': ++h.host.seq,
      'node': _node,
      'event': {'type': 'spend_changed', 'spend': _spend(3)},
    });
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.spend?.roles['macro'], 3);
    await h.stop(tester);
  });

  testWidgets('节点变化和状态帧更新节点列表；正在看的节点 resync 时重拉', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);

    h.host.last.push({'type': 'node_changed', 'node': _info('node_sh', '上海二号', state: 'offline'), 'removed': false});
    h.host.last.push({
      'type': 'node_status',
      'node': _node,
      'status': {'at_ms': 5, 'cpu_percent': 12, 'cpus': 4},
    });
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.nodes.map((n) => n.id), ['local', _node, 'node_sh']);
    expect(h.state.nodes[1].status?.cpuPercent, 12);

    // node_changed 不带状态时留着上一次的。
    h.host.last.push({'type': 'node_changed', 'node': _info(_node, '北京一号改名'), 'removed': false});
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.nodes[1].name, '北京一号改名');
    expect(h.state.nodes[1].status?.cpuPercent, 12);

    h.host.last.push({'type': 'node_changed', 'node': _info('node_sh', '上海二号'), 'removed': true});
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.nodes.map((n) => n.id), ['local', _node]);

    await h.state.switchNode(_node);
    await tester.pump(const Duration(seconds: 1));
    int agentsCalls() => h.host.requests.where((r) => r['type'] == 'list_agents').length;
    final calls = agentsCalls();
    h.host.last.push({'type': 'node_resync', 'node': 'local'});
    await tester.pump(const Duration(seconds: 1));
    expect(agentsCalls(), calls, reason: '别的节点 resync 不管');
    h.host.last.push({'type': 'node_resync', 'node': _node});
    await tester.pump(const Duration(seconds: 1));
    expect(agentsCalls(), greaterThan(calls), reason: '正在看的节点 resync 整个重拉');
    await h.stop(tester);
  });

  testWidgets('点节点转来的通知：先换到那个节点', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    h.notifier.tap('$_node\nt9');
    await tester.pump(const Duration(seconds: 1));
    expect(h.state.node, _node);
    expect(h.state.pendingOpen, isNull, reason: '主界面已经处理了点开的去向');
    await h.stop(tester);
  });

  testWidgets('设置“通用”里能选节点', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    await h.openSettings(tester, page: '通用');
    final picker = find.byKey(const ValueKey('node-picker'));
    expect(picker, findsOneWidget);
    await tester.tap(picker);
    await tester.pumpAndSettle();
    await tester.tap(find.text('北京一号').last);
    await tester.pumpAndSettle();
    expect(h.state.node, _node);
    await h.stop(tester);
  });

  // ---------- #229：记住上次看的节点、天穹上看得到在哪个节点 ----------

  testWidgets('换过的节点记在本机，重开 App 回到它，第一次拉员工就带上节点', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    await h.state.switchNode(_node);
    await tester.pumpAndSettle();
    const key = 'ui.node:https://ip.example.com';
    expect(h.secrets.values[key], _node);
    await h.stop(tester);

    final again = _hub();
    again.secrets.values.addAll(h.secrets.values);
    await again.start(tester);
    expect(again.state.node, _node);
    expect(again.state.agents.map((a) => a.id), ['bj-1']);
    final agentReqs = again.host.requests.where((r) => r['type'] == 'list_agents').toList();
    expect(agentReqs, isNotEmpty);
    expect(agentReqs.every((r) => r['node'] == _node), isTrue, reason: '不先画一遍总控的员工');

    // 换回总控：忘掉记录。
    await again.state.switchNode(kLocalNode);
    await tester.pumpAndSettle();
    expect(again.secrets.values.containsKey(key), isFalse);
    await again.stop(tester);
  });

  testWidgets('记的节点不在了：留在总控、忘掉它，天穹的节点胶囊上写一句，点一下清掉', (tester) async {
    final h = _hub();
    const key = 'ui.node:https://ip.example.com';
    h.secrets.values[key] = 'node_gone';
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    expect(h.state.node, isNull);
    expect(h.secrets.values.containsKey(key), isFalse);
    expect(h.state.nodeNotice, '上次看的节点 node_gone 不在了，回到总控');
    final text = find.byKey(const ValueKey('footer-status-text'));
    expect(tester.widget<Text>(text).data, '上次看的节点 node_gone 不在了，回到总控');

    await tester.tap(find.byKey(const ValueKey('footer-status')));
    await tester.pumpAndSettle();
    expect(h.state.nodeNotice, isNull);
    await h.stop(tester);
  });

  testWidgets('天穹左下的胶囊写正在看的节点和状态，点它弹节点列表，选了就换', (tester) async {
    final h = _hub();
    h.host.handlers['list_nodes'] = (_) => [
      _info('local', '总控', hub: true),
      _info(_node, '北京一号'),
      _info('node_sh', '上海二号', state: 'offline'),
    ];
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    final text = find.byKey(const ValueKey('footer-status-text'));
    expect(tester.widget<Text>(text).data, '节点 · 总控');

    await tester.tap(find.byKey(const ValueKey('footer-status')));
    await tester.pumpAndSettle();
    expect(find.text('上海二号（离线）'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('node-menu-$_node')));
    await tester.pumpAndSettle();
    expect(h.state.node, _node);
    expect(tester.widget<Text>(text).data, '节点 · 北京一号');

    // 换到离线的节点：胶囊上写离线，点是灰的。
    await h.state.switchNode('node_sh');
    await tester.pumpAndSettle();
    expect(tester.widget<Text>(text).data, '节点 · 上海二号（离线）');
    final dot = tester.widget<Container>(find.byKey(const ValueKey('footer-status-dot')));
    expect((dot.decoration as BoxDecoration).color, const Color(0xFF8E8E93));
    await h.stop(tester);
  });

  testWidgets('单台主机：左下胶囊照旧写连接状态，点它打开设置', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    final text = find.byKey(const ValueKey('footer-status-text'));
    expect(tester.widget<Text>(text).data, '已连接 · ip.example.com');
    expect(find.byIcon(Icons.unfold_more_rounded), findsNothing);
    await h.stop(tester);
  });
}
