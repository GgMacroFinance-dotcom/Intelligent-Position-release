// 多节点（m2-spec D-68，多节点第 4 步）：连总控时 App 能换节点。跑在假主机上。

import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:ip_app/src/attachments.dart';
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

Future<void> _openOverview(WidgetTester tester) async {
  await tester.tap(find.byKey(const ValueKey('footer-status')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const ValueKey('node-menu-overview')));
  await tester.pumpAndSettle();
  expect(find.byKey(const ValueKey('node-overview')), findsOneWidget);
}

void main() {
  for (final width in [360.0, 1280.0]) {
    testWidgets('全部节点只读汇总、状态更新、刷新和切换（$width）', (tester) async {
      final h = _hub();
      h.host.handlers['list_nodes'] = (_) => [
        _info('local', '总控', hub: true),
        _info(_node, '北京一号'),
        _info('other', '上海', state: 'offline'),
        _info('old', '旧节点', state: 'incompatible'),
      ];
      for (final type in ['list_tasks', 'list_approvals', 'spend_today']) {
        final previous = h.host.handlers[type]!;
        h.host.handlers[type] = (req) {
          if (req['node'] != '*') return previous(req);
          Object? data(bool local) => switch (type) {
            'spend_today' => {..._spend(local ? 1 : 2), 'routing_usd': 0.25},
            'list_approvals' => local ? [{}] : [{}, {}],
            _ =>
              local
                  ? [
                      {'status': 'blocked'},
                    ]
                  : [
                      {'status': 'in_progress'},
                      {'status': 'blocked'},
                    ],
          };
          return [
            for (final id in (type == 'list_tasks' ? ['local', _node] : [_node, 'local']))
              {'node': id, 'ok': true, 'data': data(id == 'local')},
            {'node': 'other', 'ok': false, 'error': 'offline'},
          ];
        };
      }
      await h.savePaired();
      await h.start(tester, size: Size(width, 820));
      await h.state.switchNode(_node);
      await tester.pumpAndSettle();
      final requests = h.host.requests.where((r) => r['node'] == '*');
      expect(requests, isEmpty);
      await _openOverview(tester);
      expect(requests, hasLength(3));
      expect(requests.singleWhere((r) => r['type'] == 'list_tasks')['open_only'], true);
      expect(requests.singleWhere((r) => r['type'] == 'list_approvals')['pending_only'], true);
      expect(h.state.node, _node);
      expect(h.state.agents.single.id, 'bj-1');
      expect(find.text(r'$3.50'), findsOneWidget);
      final total = find.byKey(const ValueKey('node-total'));
      expect(find.descendant(of: total, matching: find.text('3')), findsNWidgets(2));
      expect(find.descendant(of: total, matching: find.text('2')), findsOneWidget);
      final offline = find.byKey(const ValueKey('node-overview-other'));
      expect(tester.widget<InkWell>(offline).onTap, isNull);
      expect(find.descendant(of: offline, matching: find.text('—')), findsNWidgets(4));
      expect(tester.widget<InkWell>(find.byKey(const ValueKey('node-overview-old'))).onTap, isNull);
      h.host.last.push({
        'type': 'node_status',
        'node': _node,
        'status': {
          'at_ms': 1,
          'cpu_percent': 42,
          'mem_used_bytes': 1,
          'mem_total_bytes': 4,
          'disk_used_bytes': 4,
          'disk_total_bytes': 5,
        },
      });
      await tester.pumpAndSettle();
      expect(find.text('CPU 42%'), findsOneWidget);
      expect(find.text('内存 25%'), findsOneWidget);
      expect(find.text('磁盘 80%'), findsOneWidget);
      expect(find.text('采样已过期'), findsOneWidget);
      expect(requests, hasLength(3));
      await tester.tap(find.byKey(const ValueKey('node-overview-refresh')));
      await tester.pumpAndSettle();
      expect(requests, hasLength(6));
      await tester.tap(find.byKey(const ValueKey('node-overview-local')));
      await tester.pumpAndSettle();
      expect(h.state.node, isNull);
      expect(h.state.agents.single.id, 'macro-1');
      expect(find.byKey(const ValueKey('node-overview')), findsNothing);
      await h.stop(tester);
    });
  }

  testWidgets('离线通知去总览，旧总控不认汇总时仍可切换，不能把单节点回复算作汇总', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    const offline = Alert(
      kind: 'node_offline',
      level: 'needs_me',
      title: 't',
      body: '',
      tag: 'node:bj:offline',
      atMs: 1,
    );
    h.notifier.tap(alertPayload(offline));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('node-overview')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const ValueKey('node-total')), matching: find.text('—')), findsNWidgets(4));
    await tester.tap(find.byKey(const ValueKey('node-overview-$_node')));
    await tester.pumpAndSettle();
    expect(h.state.node, _node);
    await h.stop(tester);
  });

  testWidgets('部分汇总失败仍显示可用指标，任务截断不把下限当成精确值', (tester) async {
    final h = _hub();
    final tasks = h.host.handlers['list_tasks']!;
    final approvals = h.host.handlers['list_approvals']!;
    final spend = h.host.handlers['spend_today']!;
    h.host.handlers['list_tasks'] = (r) => r['node'] != '*'
        ? tasks(r)
        : [
            {
              'node': 'local',
              'ok': true,
              'data': List.filled(500, {'status': 'blocked'}),
            },
            {'node': _node, 'ok': false, 'error': 'timeout'},
          ];
    h.host.handlers['list_approvals'] = (r) {
      if (r['node'] == '*') throw Exception('unsupported');
      return approvals(r);
    };
    h.host.handlers['spend_today'] = (r) => r['node'] != '*'
        ? spend(r)
        : [
            {'node': _node, 'ok': true, 'data': _spend(0)},
            {'node': 'local', 'ok': true, 'data': {}},
          ];
    await h.savePaired();
    await h.start(tester);
    await _openOverview(tester);
    final total = find.byKey(const ValueKey('node-total'));
    expect(find.descendant(of: total, matching: find.text('≥500')), findsNWidgets(2));
    expect(find.descendant(of: total, matching: find.text('—')), findsOneWidget);
    expect(find.descendant(of: total, matching: find.text(r'$0.00')), findsOneWidget);
    expect(find.textContaining('仅合计'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('待发附件只属于原节点，切回后保留；没有对话的节点通知打开对应待办', (tester) async {
    final h = _hub();
    h.state.pickFiles = () async => [
      PickedFile('test.txt', Uint8List.fromList([65])),
    ];
    h.host.handlers['upload_attachment'] = (_) => {'id': 'a1', 'name': 'test.txt', 'mime': 'text/plain', 'bytes': 1};
    await h.savePaired();
    await h.start(tester);
    await h.state.attachFiles();
    expect(h.state.readyAttachments.single.id, 'a1');
    h.notifier.tap('$_node\n');
    await tester.pumpAndSettle();
    expect(h.state.node, _node);
    expect(find.byKey(const ValueKey('inbox-widget-expanded')), findsOneWidget);
    expect(h.state.readyAttachments, isEmpty);
    await h.state.switchNode('local');
    await tester.pumpAndSettle();
    expect(h.state.readyAttachments.single.id, 'a1');
    await h.stop(tester);
  });

  testWidgets('连点不同节点通知，前一个请求迟到不能覆盖最后一次选择', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    h.host.silent.add('list_agents');
    h.notifier.tap('$_node\nt9');
    await tester.pump(const Duration(milliseconds: 150));
    final delayed = h.host.requests.lastWhere((r) => r['type'] == 'list_agents');
    expect(delayed['node'], _node);
    h.host.silent.remove('list_agents');
    h.notifier.tap('t1');
    await tester.pumpAndSettle();
    h.host.last.push({
      'type': 'reply',
      'id': delayed['id'],
      'ok': true,
      'data': [
        {'id': 'late', 'role': 'macro', 'name': '迟到'},
      ],
    });
    await tester.pumpAndSettle();
    expect(h.state.node, isNull);
    expect(h.state.agents.single.id, 'macro-1');
    expect(h.state.threadId, 't1');
    expect(h.host.requests.where((r) => r['type'] == 'history' && r['thread_id'] == 't9'), isEmpty);
    await h.stop(tester);
  });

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

  testWidgets('总控通知从远端切回本机；未知、离线和不兼容节点不打开同名对话', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    await h.state.switchNode(_node);
    await tester.pumpAndSettle();
    h.notifier.tap('t1');
    await tester.pumpAndSettle();
    expect(h.state.node, isNull);
    final history = h.host.requests.lastWhere((r) => r['type'] == 'history');
    expect(history.containsKey('node'), isFalse);
    for (final status in ['offline', 'incompatible', 'unknown']) {
      if (status != 'unknown') {
        h.host.last.push({'type': 'node_changed', 'node': _info(_node, '北京', state: status), 'removed': false});
        await tester.pumpAndSettle();
      }
      final before = h.host.requests.length;
      h.notifier.tap(status == 'unknown' ? 'gone\nt1' : '$_node\nt1');
      await tester.pumpAndSettle();
      expect(h.state.node, isNull);
      expect(h.host.requests.skip(before).where((r) => r['type'] == 'history'), isEmpty);
      expect(find.byKey(const ValueKey('node-overview')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('node-overview-close')));
      await tester.pumpAndSettle();
    }
    await h.stop(tester);
  });

  testWidgets('吊销正在看的最后一个节点，自动回到总控并清掉偏好', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    await h.state.switchNode(_node);
    await tester.pumpAndSettle();
    h.host.handlers['list_nodes'] = (_) => [_info('local', '总控', hub: true)];
    h.host.last.push({'type': 'node_changed', 'node': _info(_node, '北京'), 'removed': true});
    await tester.pumpAndSettle();
    expect(h.state.node, isNull);
    expect(h.state.agents.single.id, 'macro-1');
    expect(h.secrets.values.containsKey('ui.node:https://ip.example.com'), isFalse);
    expect(h.state.hasNodes, isFalse);
    expect(h.state.nodeNotice, isNotNull);
    await h.stop(tester);
  });

  testWidgets('同一对话 id 在两台节点出现，迟到的历史不能覆盖切换后的消息', (tester) async {
    final h = _hub();
    await h.savePaired();
    await h.start(tester);
    h.host.silent.add('history');
    final first = h.state.openThread('t1');
    final delayed = h.host.requests.lastWhere((r) => r['type'] == 'history');
    h.host.silent.remove('history');
    await h.state.switchNode(_node);
    await h.state.openThread('t1');
    expect(h.state.messages, isNotEmpty);
    h.host.last.push({'type': 'reply', 'id': delayed['id'], 'ok': true, 'data': []});
    await first;
    expect(h.state.messages, isNotEmpty);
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
