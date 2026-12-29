// 主员工的叫停、暂停入口（m2-spec D-49、D-57，issue #231）：输入区两下确认叫停，顶栏暂停 / 恢复，有小兵时选要不要连带。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'harness.dart';

Harness _lead() {
  final h = Harness();
  h.host.handlers['list_roles'] = (_) => [
    {
      'id': 'macro',
      'name': '宏观研究员',
      'description': 'd',
      'model': {'default': 'fake/m'},
      'coordinator': true,
    },
  ];
  h.host.handlers['list_agents'] = (_) => [
    {'id': 'lead-1', 'role': 'macro', 'name': '小宏'},
    {'id': 's-1', 'role': 'macro', 'name': '核对兵', 'lead': 'lead-1'},
  ];
  h.host.handlers['stop_agent'] = (req) => {'running': 't-1', 'queued': <Object>[]};
  h.host.handlers['pause_agent'] = (req) => [
    {'agent_id': req['agent_id'], 'paused_by': '张三的手机'},
    if (req['cascade'] == true) {'agent_id': 's-1', 'paused_by': '张三的手机'},
  ];
  h.host.handlers['resume_agent'] = (req) => [
    {'agent_id': req['agent_id']},
    if (req['cascade'] == true) {'agent_id': 's-1'},
  ];
  return h;
}

List<Map<String, Object?>> _sent(Harness h, String type) => h.host.requests.where((r) => r['type'] == type).toList();

void main() {
  for (final width in [390.0, 1280.0]) {
    testWidgets('暂停取消本轮后，顶部和小组进程仍跟随主机单独恢复（$width）', (tester) async {
      final h = _lead();
      await h.savePaired();
      await h.start(tester, size: Size(width, 850));
      h.host.event({'type': 'turn_started', 'agent_id': 'lead-1', 'thread_id': 't-1'});
      await tester.pumpAndSettle();
      h.host.event({
        'type': 'turn_cancelled',
        'thread_id': 't-1',
        'agent_id': 'lead-1',
        'by': '测试',
        'dropped': <Object>[],
        'paused': true,
      });
      for (final id in ['lead-1', 's-1']) {
        h.host.event({'type': 'agent_pause_changed', 'agent_id': id, 'paused_by': '测试'});
      }
      await tester.pumpAndSettle();
      expect(find.text('2 paused'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('top-task-hud-trigger')));
      await tester.pumpAndSettle();
      final lead = find.byKey(const ValueKey('squad-paused-lead-1'));
      final sub = find.byKey(const ValueKey('squad-paused-s-1'));
      expect(lead, findsOneWidget);
      expect(sub, findsOneWidget);
      expect(find.text('当前没有执行中的小组进程，所有小组均在轨待命。'), findsNothing);
      h.host.event({'type': 'agent_pause_changed', 'agent_id': 'lead-1'});
      await tester.pumpAndSettle();
      expect(lead, findsNothing);
      expect(sub, findsOneWidget);
      expect(find.text('1 paused'), findsOneWidget);
      h.host.event({'type': 'agent_pause_changed', 'agent_id': 's-1'});
      await tester.pumpAndSettle();
      expect(sub, findsNothing);
      expect(find.text('1 paused'), findsNothing);
      expect(_sent(h, 'pause_agent'), isEmpty);
      expect(_sent(h, 'resume_agent'), isEmpty);
      await h.stop(tester);
    });
  }

  for (final id in ['lead-1', 's-1']) {
    testWidgets('从小组进程的暂停行打开对应工作窗，不会自动恢复 $id', (tester) async {
      final h = _lead();
      await h.savePaired();
      await h.start(tester, size: const Size(1280, 850));
      h.host.event({'type': 'agent_pause_changed', 'agent_id': id, 'paused_by': '测试'});
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('top-task-paused')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('top-task-hud-trigger')));
      await tester.pumpAndSettle();
      final row = find.byKey(ValueKey('squad-paused-$id'));
      expect(find.descendant(of: row, matching: find.text('已暂停')), findsOneWidget);
      await tester.tap(row);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('squad-progress-panel')), findsNothing);
      if (id == 'lead-1') {
        expect(find.byKey(const ValueKey('agent-pause-lead-1')), findsOneWidget);
      } else {
        expect(find.byKey(const ValueKey('subagent-panel-s-1')), findsOneWidget);
      }
      expect(_sent(h, 'resume_agent'), isEmpty);
      expect(_sent(h, 'stop_agent'), isEmpty);
      await h.stop(tester);
    });
  }

  testWidgets('员工在做一轮时输入区有叫停，点两下才发 stop_agent；3 秒不点退回', (tester) async {
    final h = _lead();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.byKey(const ValueKey('sun')));
    await tester.pumpAndSettle();

    final stop = find.byKey(const ValueKey('composer-stop'));
    expect(stop, findsNothing, reason: '空闲时不显示');

    h.host.event({'type': 'turn_started', 'agent_id': 'lead-1', 'thread_id': 't-1'});
    await tester.pump(const Duration(milliseconds: 50));
    expect(stop, findsOneWidget);

    // 第一下只是变成“确认叫停”，不发请求；3 秒不点退回。
    await tester.tap(stop);
    await tester.pump();
    expect(find.text('确认叫停'), findsOneWidget);
    expect(_sent(h, 'stop_agent'), isEmpty);
    await tester.pump(const Duration(seconds: 4));
    await tester.pumpAndSettle();
    expect(find.text('确认叫停'), findsNothing);

    // 连点两下：发 stop_agent，只停他自己。
    await tester.tap(stop);
    await tester.pump();
    await tester.tap(stop);
    await tester.pump(const Duration(milliseconds: 50));
    final sent = _sent(h, 'stop_agent');
    expect(sent, hasLength(1));
    expect(sent.single, containsPair('agent_id', 'lead-1'));
    expect(sent.single.containsKey('cascade'), isFalse);

    // 主机推 turn_cancelled 后按钮收起，对话底部写谁叫停的。
    h.host.event({
      'type': 'turn_cancelled',
      'agent_id': 'lead-1',
      'thread_id': 't-1',
      'by': '张三的手机',
      'dropped': <Object>[],
      'paused': false,
    });
    await tester.pumpAndSettle();
    expect(stop, findsNothing);
    expect(h.state.turnNote['t-1'], '张三的手机 叫停了 小宏 的这轮工作');

    await h.stop(tester);
  });

  testWidgets('顶栏暂停：有小兵时先选要不要连带；暂停后状态胶囊和按钮跟着变', (tester) async {
    final h = _lead();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.byKey(const ValueKey('sun')));
    await tester.pumpAndSettle();

    final pause = find.byKey(const ValueKey('agent-pause'));
    expect(pause, findsOneWidget);
    expect(find.text('已暂停'), findsNothing);

    // 连同小兵一起暂停：pause_agent 带 cascade。
    await tester.tap(pause);
    await tester.pumpAndSettle();
    await tester.tap(find.text('连同麾下小兵一起暂停'));
    await tester.pumpAndSettle();
    var sent = _sent(h, 'pause_agent');
    expect(sent, hasLength(1));
    expect(sent.single, containsPair('agent_id', 'lead-1'));
    expect(sent.single, containsPair('cascade', true));
    expect(h.state.pausedAgents, {'lead-1': '张三的手机', 's-1': '张三的手机'});
    expect(find.text('已暂停'), findsWidgets);
    expect(find.byIcon(Icons.play_arrow_rounded), findsOneWidget);

    // 只恢复他自己：resume_agent 不带 cascade，小兵还暂停着。
    await tester.tap(pause);
    await tester.pumpAndSettle();
    await tester.tap(find.text('只恢复他自己'));
    await tester.pumpAndSettle();
    sent = _sent(h, 'resume_agent');
    expect(sent, hasLength(1));
    expect(sent.single.containsKey('cascade'), isFalse);
    expect(h.state.pausedAgents, {'s-1': '张三的手机'});
    expect(find.byIcon(Icons.pause_rounded), findsOneWidget);

    await h.stop(tester);
  });

  testWidgets('没有小兵时点暂停直接发，不弹菜单', (tester) async {
    final h = _lead();
    h.host.handlers['list_agents'] = (_) => [
      {'id': 'lead-1', 'role': 'macro', 'name': '小宏'},
    ];
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.byKey(const ValueKey('sun')));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('agent-pause')));
    await tester.pumpAndSettle();
    expect(find.text('只暂停他自己'), findsNothing);
    final sent = _sent(h, 'pause_agent');
    expect(sent, hasLength(1));
    expect(sent.single.containsKey('cascade'), isFalse);
    expect(h.state.pausedAgents, {'lead-1': '张三的手机'});

    await h.stop(tester);
  });
}
