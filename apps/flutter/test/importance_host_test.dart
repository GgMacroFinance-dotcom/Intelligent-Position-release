// 星球大小存在主机上、模型端点满了时的排队（m2-spec D-47，backlog F-23 ④）、岗位预算用满的反馈（D-55）。跑在假主机上。

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/agent_panel.dart';
import 'package:ip_app/src/ui/shell/planet_importance.dart';

import 'harness.dart';

Map<String, Object?> _role(String id, String name) => {
  'id': id,
  'name': name,
  'description': name,
  'model': {'default': 'openai/gpt-6-luna', 'escalate': null},
  'budget_per_day_usd': 4.0,
  if (id == 'coordinator') 'coordinator': true,
};

/// 宽窗口、三位员工：太阳 chief，alpha、beta。主机认重要度和排队的请求。
Harness _host({List<Map<String, Object?>> importance = const [], List<Object?> contention = const []}) {
  final h = Harness();
  var table = [...importance];
  h.host.handlers.addAll({
    'list_roles': (_) => [_role('coordinator', '协调员'), _role('research', '研究'), _role('ops', '运营')],
    'list_agents': (_) => [
      {'id': 'chief', 'role': 'coordinator', 'name': '小协'},
      {'id': 'alpha', 'role': 'research', 'name': '小研'},
      {'id': 'beta', 'role': 'ops', 'name': '小运'},
    ],
    'list_approvals': (_) => const <Object>[],
    'list_agent_importance': (_) => table,
    'set_agent_importance': (req) {
      table = [
        for (final i in table)
          if (i['agent_id'] != req['agent_id']) i,
        {'agent_id': req['agent_id'], 'importance': req['importance'], 'updated_at_ms': req['updated_at_ms'] ?? 1},
      ];
      return table;
    },
    'clear_agent_importance': (req) {
      table = [
        for (final i in table)
          if (i['agent_id'] != req['agent_id']) i,
      ];
      return table;
    },
    'list_resource_contention': (_) => contention,
  });
  return h;
}

Map<String, Object?> _queue(List<(String, bool, int)> entries, {String endpoint = 'deepseek'}) => {
  'kind': 'concurrency_cap',
  'endpoint': endpoint,
  'capacity': 1,
  'occurred_at_ms': 5000,
  'summary': entries.isEmpty
      ? '模型端点 $endpoint 不挤了'
      : '模型端点 $endpoint 同时最多 1 个请求，已满，${entries.where((e) => !e.$2).length} 位员工在排队',
  'queue': [
    for (final (i, (id, running, pct)) in entries.indexed)
      {
        'agent_id': id,
        'rank': i + 1,
        'effective_importance': pct / 100,
        'disposition': running ? 'prioritized' : 'queued',
        if (!running && i > 0 && !entries[i - 1].$2) 'waiting_behind_agent_id': entries[i - 1].$1,
        'reason': running ? '正在用 $endpoint' : '重要度 $pct%，按重要度排',
      },
  ],
};

void main() {
  testWidgets('连上时换上主机的大小；滚轮停手后交给主机；别的设备调了跟着换；主机拒了重拉；复位交给主机', (tester) async {
    final h = _host(
      importance: [
        {'agent_id': 'alpha', 'importance': 0.8, 'updated_at_ms': 100},
      ],
    );
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    expect(h.state.importanceOnHost, isTrue);
    expect(h.state.manualImportanceFor('alpha')?.importance, 0.8);
    expect(h.state.hasManualImportance('beta'), isFalse);

    // 滚轮放大 beta：滚的时候不发，停手 300ms 后发一次。
    final pointer = TestPointer(1, PointerDeviceKind.mouse);
    await tester.sendEventToBinding(pointer.hover(tester.getCenter(find.byKey(const ValueKey('planet-beta')))));
    await tester.pump();
    await tester.sendEventToBinding(pointer.scroll(const Offset(0, -180)));
    await tester.pump();
    await tester.sendEventToBinding(pointer.scroll(const Offset(0, -180)));
    await tester.pump();
    expect(h.host.requests.where((r) => r['type'] == 'set_agent_importance'), isEmpty);
    // 滚的时候别的设备推来的表不盖掉本机刚调的。
    h.host.event({
      'type': 'agent_importance_changed',
      'importance': [
        {'agent_id': 'alpha', 'importance': 0.8, 'updated_at_ms': 100},
      ],
    });
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.hasManualImportance('beta'), isTrue);
    final local = h.state.manualImportanceFor('beta')!;
    await tester.pump(const Duration(milliseconds: 250));
    final sent = h.host.requests.where((r) => r['type'] == 'set_agent_importance').toList();
    expect(sent, hasLength(1));
    expect(sent.single['agent_id'], 'beta');
    expect(sent.single['importance'], closeTo(local.importance, 1e-4));
    expect(sent.single['updated_at_ms'], local.updatedAtMs);
    await tester.pump(const Duration(milliseconds: 1200));
    expect(h.state.manualImportanceFor('beta')!.importance, closeTo(local.importance, 1e-4));

    // 别的设备把 alpha 调小了。
    h.host.event({
      'type': 'agent_importance_changed',
      'importance': [
        {'agent_id': 'alpha', 'importance': 0.2, 'updated_at_ms': 300},
        {'agent_id': 'beta', 'importance': local.importance, 'updated_at_ms': local.updatedAtMs},
      ],
    });
    await tester.pump();
    expect(h.state.manualImportanceFor('alpha')?.importance, 0.2);

    // 主机拒了：重拉主机的表盖回去。
    h.host.handlers['set_agent_importance'] = (_) => throw '找不到员工 alpha';
    h.state.setManualImportance('alpha', 0.9);
    await tester.pump();
    await tester.pump();
    expect(h.host.requests.last['type'], 'list_agent_importance');
    expect(h.state.manualImportanceFor('alpha')?.importance, 0.8, reason: '假主机的表没被那次失败的请求改过');

    // 三栏窗口里复位：交给主机。
    await tester.tap(find.byKey(const ValueKey('planet-beta')));
    await tester.pumpAndSettle();
    expect(find.byType(AgentPanel), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('agent-importance-reset-beta')));
    await tester.pumpAndSettle();
    expect(h.host.requests.lastWhere((r) => r['type'] == 'clear_agent_importance')['agent_id'], 'beta');
    expect(h.state.hasManualImportance('beta'), isFalse);
    await h.stop(tester);
  });

  testWidgets('旧主机没有重要度表：调好的大小只留在本机，不发请求', (tester) async {
    final h = _host();
    h.host.handlers
      ..remove('list_agent_importance')
      ..remove('set_agent_importance')
      ..remove('list_resource_contention');
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    expect(h.state.importanceOnHost, isFalse);
    h.state.setManualImportance('beta', 0.7);
    await tester.pumpAndSettle();
    expect(h.state.manualImportanceFor('beta')?.importance, 0.7);
    expect(h.host.requests.where((r) => r['type'] == 'set_agent_importance'), isEmpty);
    expect(find.byKey(const ValueKey('contention-strip')), findsNothing);
    await h.stop(tester);
  });

  testWidgets('模型端点满了：天穹右上角列出先后，点开排最前的；三栏窗口写排第几；不挤了就收起', (tester) async {
    final h = _host(
      contention: [
        _queue([('chief', true, 50), ('beta', false, 90), ('alpha', false, 20)]),
      ],
    );
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    final strip = find.byKey(const ValueKey('contention-strip'));
    expect(strip, findsOneWidget);
    expect(find.descendant(of: strip, matching: find.textContaining('2 位员工在排队')), findsOneWidget);
    expect(find.descendant(of: strip, matching: find.text('先后：小运 › 小研')), findsOneWidget);
    final queued = h.state.contentionFeed.queuedFor('alpha');
    expect(queued?.entry.rank, 3);
    expect(queued?.entry.waitingBehindAgentId, 'beta');
    expect(h.state.contentionFeed.queuedFor('chief'), isNull, reason: '正在用的不算排队');

    // 主机推来新的队伍：beta 拿到了位置，只剩 alpha。
    h.host.event({
      'type': 'resource_contention',
      'contention': _queue([('beta', true, 90), ('alpha', false, 20)]),
    });
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.descendant(of: strip, matching: find.text('先后：小研')), findsOneWidget);

    // 点提示条打开排最前的 alpha，重要度卡片写着排第几。
    await tester.tap(strip);
    await tester.pumpAndSettle();
    expect(find.byType(AgentPanel), findsOneWidget);
    final line = find.byKey(const ValueKey('agent-importance-queue-alpha'));
    expect(line, findsOneWidget);
    expect(tester.widget<Text>(line).data, '在排队：deepseek 满了，排第 2 位 · 重要度 20%，按重要度排');

    // 不挤了：卡片里的那行没了；关掉三栏窗口后天穹上也没有提示条。
    h.host.event({'type': 'resource_contention', 'contention': _queue([])});
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byKey(const ValueKey('agent-importance-queue-alpha')), findsNothing);
    expect(h.state.contentionFeed.current, isNull);
    await h.stop(tester);
  });

  testWidgets('岗位预算用满（D-55）：天穹右上角写停着的员工，点开看到原因；和同名的端点各算各的；预算够了就收起', (tester) async {
    Map<String, Object?> capped({bool cleared = false}) => {
      'kind': 'role_budget_cap',
      'endpoint': 'research',
      'capacity': 0,
      'occurred_at_ms': 9000,
      'summary': cleared ? '' : '岗位「研究」今天的预算用满了（已用 \$4.0100，上限 \$4.00），这个岗位的员工停下了，UTC 0 点后恢复；急用可以调高预算',
      'queue': [
        if (!cleared)
          {
            'agent_id': 'alpha',
            'rank': 1,
            'effective_importance': 0.5,
            'disposition': 'paused',
            'reason': '岗位今天的预算用满了，UTC 0 点后恢复',
          },
      ],
      if (!cleared) 'budget': {'role_id': 'research', 'spent_usd': 4.01, 'limit_usd': 4.0},
    };
    final h = _host(contention: [capped()]);
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    final strip = find.byKey(const ValueKey('contention-strip'));
    expect(strip, findsOneWidget);
    expect(find.descendant(of: strip, matching: find.textContaining('预算用满了')), findsOneWidget);
    expect(find.descendant(of: strip, matching: find.text('停着：小研')), findsOneWidget);
    expect(h.state.contentionFeed.pausedFor('alpha')?.entry.reason, '岗位今天的预算用满了，UTC 0 点后恢复');
    expect(h.state.contentionFeed.queuedFor('alpha'), isNull, reason: '停着不算排队');

    // 一个也叫 research 的模型端点满了：两份反馈各算各的。
    h.host.event({
      'type': 'resource_contention',
      'contention': _queue([('chief', true, 50), ('beta', false, 90)], endpoint: 'research'),
    });
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.contentionFeed.active.length, 2);

    // 点开停着的 alpha（排队的那份更新，提示条先显示它；直接打开 alpha 的窗口看卡片）。
    await tester.tap(find.byKey(const ValueKey('planet-alpha')));
    await tester.pumpAndSettle();
    final line = find.byKey(const ValueKey('agent-importance-paused-alpha'));
    expect(line, findsOneWidget);
    expect(tester.widget<Text>(line).data, '停着：岗位今天的预算用满了，UTC 0 点后恢复');

    // 预算够了：主机推空队伍，停着的那行没了，端点那份还在。
    h.host.event({'type': 'resource_contention', 'contention': capped(cleared: true)});
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byKey(const ValueKey('agent-importance-paused-alpha')), findsNothing);
    expect(h.state.contentionFeed.active.single.kind, ResourceContentionKind.concurrencyCap);
    await h.stop(tester);
  });

  testWidgets('限流在等重试、预算紧张退回默认模型（D-62）：右上角列出受影响的员工，卡片写原因，清掉就收起', (tester) async {
    Map<String, Object?> limited({bool cleared = false}) => {
      'kind': 'rate_limited',
      'endpoint': 'deepseek',
      'capacity': 4,
      'occurred_at_ms': 9000,
      'summary': cleared ? '' : '模型端点「deepseek」限流了（返回 429），1 位员工等一会儿自动重试',
      'queue': [
        if (!cleared)
          {
            'agent_id': 'beta',
            'rank': 1,
            'effective_importance': 0.5,
            'disposition': 'retrying',
            'reason': '端点限流了，4 秒后第 2 次重试',
          },
      ],
    };
    Map<String, Object?> downgraded({bool cleared = false}) => {
      'kind': 'budget_downgrade',
      'endpoint': 'research',
      'capacity': 0,
      'occurred_at_ms': 9500,
      'summary': cleared ? '' : '岗位「研究」今天的预算用到了 85%（\$3.4000 / \$4.00），要升级的轮次只给协调员和重要度高的员工；1 位员工这一轮用默认模型',
      'queue': [
        if (!cleared)
          {
            'agent_id': 'alpha',
            'rank': 1,
            'effective_importance': 0.5,
            'disposition': 'downgraded',
            'reason': '这一轮要升级，但岗位预算紧张、重要度 50% 不到 70%，用默认模型',
          },
      ],
      if (!cleared) 'budget': {'role_id': 'research', 'spent_usd': 3.4, 'limit_usd': 4.0},
    };
    final h = _host(contention: [limited()]);
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    final strip = find.byKey(const ValueKey('contention-strip'));
    expect(find.descendant(of: strip, matching: find.textContaining('限流了')), findsOneWidget);
    expect(find.descendant(of: strip, matching: find.text('等着重试：小运')), findsOneWidget);
    expect(h.state.contentionFeed.affectedFor('beta')?.entry.disposition, ResourceQueueDisposition.retrying);
    expect(h.state.contentionFeed.queuedFor('beta'), isNull, reason: '等重试不算排队');

    // 预算紧张退回默认模型：更新的那份显示在提示条上。
    h.host.event({'type': 'resource_contention', 'contention': downgraded()});
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.descendant(of: strip, matching: find.text('用默认模型：小研')), findsOneWidget);
    expect(h.state.contentionFeed.active.first.kind, ResourceContentionKind.budgetDowngrade);

    // 员工的三栏窗口里写原因。
    await tester.tap(find.byKey(const ValueKey('planet-alpha')));
    await tester.pumpAndSettle();
    final line = find.byKey(const ValueKey('agent-importance-affected-alpha'));
    expect(tester.widget<Text>(line).data, '这一轮要升级，但岗位预算紧张、重要度 50% 不到 70%，用默认模型');

    // 都清掉：提示条收起。
    h.host.event({'type': 'resource_contention', 'contention': downgraded(cleared: true)});
    h.host.event({'type': 'resource_contention', 'contention': limited(cleared: true)});
    await tester.pump(const Duration(milliseconds: 100));
    expect(h.state.contentionFeed.active, isEmpty);
    expect(find.byKey(const ValueKey('agent-importance-affected-alpha')), findsNothing);
    await h.stop(tester);
  });

  test('排队反馈按来源记：新快照换掉同一来源的旧快照，空队伍拿掉这个来源', () async {
    final feed = LiveContentionFeed();
    final seen = <ResourceContentionSnapshot?>[];
    final sub = feed.updates.listen(seen.add);
    ResourceContentionSnapshot snap(String source, int at, {bool empty = false}) => ResourceContentionSnapshot(
      kind: ResourceContentionKind.concurrencyCap,
      source: source,
      occurredAtMs: at,
      summary: source,
      queue: empty
          ? const []
          : [
              ResourceQueueEntry(
                agentId: 'a-$source',
                rank: 2,
                effectiveImportance: 0.5,
                disposition: ResourceQueueDisposition.queued,
                reason: '排队',
              ),
            ],
    );
    feed.apply(snap('x', 1));
    feed.apply(snap('y', 2));
    expect(feed.current?.source, 'y', reason: '最近变的在前');
    expect(feed.active.map((s) => s.source), ['y', 'x']);
    expect(feed.queuedFor('a-x')?.snapshot.source, 'x');
    feed.apply(snap('y', 3, empty: true));
    expect(feed.current?.source, 'x');
    feed.replaceAll([snap('z', 4), snap('w', 5, empty: true)]);
    expect(feed.active.map((s) => s.source), ['z']);
    feed.clear();
    expect(feed.current, isNull);
    await Future<void>.delayed(Duration.zero);
    expect(seen.last, isNull);
    await sub.cancel();
    await feed.close();
  });
}
