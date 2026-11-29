// 星图页跑在假主机上：太阳是协调员、在问你的员工离太阳最近、点天体出气泡。

import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/star_map.dart' show buildStarMap;
import 'package:ip_app/src/ui/chat_page.dart' show Composer, ThreadView;
import 'package:ip_app/src/ui/shell/agent_panel.dart';
import 'package:ip_app/src/ui/shell/agent_sheet.dart';
import 'package:ip_app/src/ui/shell/celestial_body.dart';
import 'package:ip_app/src/ui/shell/orbit.dart' show OrbitPin, OrbitPinChange;
import 'package:ip_app/src/ui/shell/tokens.dart';
import 'package:ip_app/src/ui/inbox_page.dart';

import 'fake_host.dart';
import 'harness.dart';

Map<String, Object?> role(String id, String name, num? budget) => {
  'id': id,
  'name': name,
  'description': '',
  'model': {'default': 'fake/m'},
  'budget_per_day_usd': budget,
};

Harness staffed() {
  final h = Harness();
  h.host.handlers.addAll({
    'list_roles': (_) => [role('coordinator', '协调员', 10), role('macro', '宏观研究员', 2), role('ops', '运维测试', null)],
    'list_agents': (_) => [
      {'id': 'coord-1', 'role': 'coordinator', 'name': '小协'},
      {'id': 'macro-1', 'role': 'macro', 'name': '小宏'},
      {'id': 'ops-1', 'role': 'ops', 'name': '小维'},
    ],
    'list_approvals': (_) => [approval('q1', kind: 'agent_question', thread: 'tq')],
    'list_tasks': (_) => [
      {
        'id': 'k1',
        'title': '数据管道升级',
        'description': '',
        'status': 'in_progress',
        'role': 'ops',
        'assignee': 'ops-1',
        'thread_id': 'tops',
        'origin_thread_id': null,
        'result': null,
        'depth': 1,
        'created_by': {'kind': 'human', 'name': '张三'},
        'created_at_ms': 1,
        'updated_at_ms': 2,
        'due_ms': null,
      },
    ],
  });
  return h;
}

/// 星图一直在动，不能 pumpAndSettle。
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

void main() {
  // 星图的测试按 1280 宽的视图写的；新外壳（>= Sizes.shellMin）里暂时没有星图，测试时把外壳的门槛调高。
  setUp(() => Sizes.shellMin = 100000);
  tearDown(() => Sizes.shellMin = 980);

  testWidgets('触控板的累计平移只应用一次，捏合和滚轮都围绕指针缩放', (tester) async {
    final h = staffed();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.text('星图'));
    await settle(tester);
    final sun = find.byKey(const ValueKey('star-coord-1'));
    final start = tester.getCenter(sun);
    final size = tester.getSize(sun);
    final anchor = start + const Offset(80, 50);
    final pad = await tester.createGesture(kind: PointerDeviceKind.trackpad);
    await pad.panZoomStart(anchor);
    await pad.panZoomUpdate(anchor, pan: const Offset(2, 1));
    await tester.pump();
    expect(tester.getCenter(sun), offsetMoreOrLessEquals(start + const Offset(2, 1)));
    const pan = Offset(32, -20);
    await pad.panZoomUpdate(anchor, pan: pan);
    await tester.pump();
    expect(tester.getCenter(sun), offsetMoreOrLessEquals(start + pan));
    expect(tester.getSize(sun), size);
    await pad.panZoomUpdate(anchor, pan: pan, scale: 1.25);
    await pad.panZoomEnd();
    await tester.pump();
    final zoomed = anchor + pan + (start - anchor) * 1.25;
    expect(tester.getCenter(sun), offsetMoreOrLessEquals(zoomed));
    expect(tester.getSize(sun).width, closeTo(size.width * 1.25, 0.001));

    final mouse = TestPointer(12, PointerDeviceKind.mouse);
    await tester.sendEventToBinding(mouse.addPointer(location: anchor));
    await tester.sendEventToBinding(mouse.scroll(const Offset(0, -12)));
    await tester.pump();
    expect(tester.getCenter(sun), offsetMoreOrLessEquals(anchor + (zoomed - anchor) * math.exp(12 / 400)));
    await tester.sendEventToBinding(mouse.scroll(const Offset(0, 12)));
    await tester.pump();
    expect(tester.getCenter(sun), offsetMoreOrLessEquals(zoomed));
    await tester.sendEventToBinding(mouse.removePointer());
    await h.stop(tester);
  });

  testWidgets('协调员是太阳，在问你的员工离太阳最近，点开出气泡', (tester) async {
    final h = staffed();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.text('星图'));
    await settle(tester);

    expect(find.text('小协 · 幕僚长'), findsOneWidget);
    expect(find.text('智能岗位 · Bot 星图'), findsOneWidget);
    final sunAt = tester.getCenter(find.byKey(const ValueKey('star-coord-1')));
    double dist(String id) => (tester.getCenter(find.byKey(ValueKey('star-$id'))) - sunAt).distance;
    // 小宏在问你（最紧急），小维有任务在做（进行中）。
    expect(dist('macro-1'), lessThan(dist('ops-1')));
    // 在问你的员工名字下面标出原因。
    expect(find.text('宏观研究员 · 在问你'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('star-macro-1')));
    await settle(tester);
    expect(find.text('为什么在这条轨道上'), findsOneWidget);
    expect(find.textContaining('在问你：'), findsWidgets);
    expect(find.byType(ApprovalCard), findsOneWidget);
    expect(find.textContaining('紧急度 100%'), findsOneWidget);
    // 打开的是它在问你的那个对话。
    expect(h.state.threadId, 'tq');
    expect(h.host.requests.where((r) => r['type'] == 'history').last['thread_id'], 'tq');

    // 点 [[关联]] 跳到幕僚长。
    await tester.tap(find.text('[[小协]]'));
    await settle(tester);
    expect(find.text('幕僚长在中心，统筹派活。'), findsOneWidget);

    await tester.tap(find.byTooltip('关闭气泡（Esc）'));
    await settle(tester);
    expect(find.text('幕僚长在中心，统筹派活。'), findsNothing);
    await h.stop(tester);
  });

  testWidgets('只有点中天体本身才打开气泡，外框的空白处不算', (tester) async {
    final h = staffed();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.text('星图'));
    await settle(tester);
    final at = tester.getCenter(find.byKey(const ValueKey('star-ops-1')));
    // 外框至少 200 宽，天体本身小得多：点在旁边 70 像素处不算点中。
    await tester.tapAt(at + const Offset(70, 0));
    await settle(tester);
    expect(find.text('为什么在这条轨道上'), findsNothing);
    await tester.tapAt(tester.getCenter(find.byKey(const ValueKey('star-ops-1'))));
    await settle(tester);
    expect(find.text('为什么在这条轨道上'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('主机记了最后回复的员工：没挂任务、审批的历史闲聊重启后也归到这位员工左栏', (tester) async {
    final h = staffed();
    h.host.handlers['list_threads'] = (_) => [
      {'thread_id': 'tchat', 'last_at_ms': 3000, 'message_count': 4, 'preview': '上周的闲聊', 'last_agent_id': 'macro-1'},
      // 刚发出、员工还没回：没有归属。旧主机不给这一项时也一样。
      {'thread_id': 'tnew', 'last_at_ms': 2000, 'message_count': 1, 'preview': '刚发的'},
    ];
    await h.savePaired();
    await h.start(tester, size: const Size(390, 844));
    expect(h.state.threadAgent['tchat'], 'macro-1');
    expect(h.state.threadAgent.containsKey('tnew'), isFalse);
    final map = buildStarMap(
      agents: h.state.agents,
      roles: h.state.roles,
      tasks: h.state.tasks,
      approvals: h.state.approvals,
      working: const {},
      failures: const {},
      now: 0,
    );
    final mine = agentThreads(h.state, map, 'macro-1');
    expect(mine.map((t) => t.threadId), contains('tchat'));
    expect(mine.firstWhere((t) => t.threadId == 'tchat').title, '上周的闲聊');
    expect(agentThreads(h.state, map, 'ops-1').map((t) => t.threadId), isNot(contains('tchat')));
    await h.stop(tester);
  });

  testWidgets('星图轨道（D-40）：用主机的表，别的设备改了跟着换，拖放后只把主机上的员工交上去', (tester) async {
    final h = staffed();
    h.host.handlers['list_orbit_pins'] = (_) => [
      {'agent_id': 'macro-1', 'orbit_track': 0, 'orbit_pinned_at': 5},
    ];
    h.host.handlers['set_orbit_pins'] = (req) => [
      for (final c in (req['changes'] as List).cast<Map<String, dynamic>>())
        if (c['orbit_track'] != null)
          {'agent_id': c['agent_id'], 'orbit_track': c['orbit_track'], 'orbit_pinned_at': c['orbit_pinned_at']},
    ];
    await h.savePaired();
    await h.start(tester, size: const Size(390, 844));
    expect(h.state.orbitPinsOnHost, isTrue);
    expect(h.state.manualOrbitPins['macro-1'], const OrbitPin(trackId: 0, pinnedAtMs: 5));

    // 本地新建的 Bot 不在主机上：主机的表换上来时它的轨道照旧。
    h.state.manualOrbitPins['local-bot'] = const OrbitPin(trackId: 1, pinnedAtMs: 6);
    h.host.event({
      'type': 'orbit_pins_changed',
      'pins': [
        {'agent_id': 'ops-1', 'orbit_track': 2, 'orbit_pinned_at': 9},
      ],
    });
    await tester.pump();
    expect(h.state.manualOrbitPins.containsKey('macro-1'), isFalse, reason: '别的设备取消了小宏的固定');
    expect(h.state.manualOrbitPins['ops-1'], const OrbitPin(trackId: 2, pinnedAtMs: 9));
    expect(h.state.manualOrbitPins['local-bot'], const OrbitPin(trackId: 1, pinnedAtMs: 6));

    // 一次拖放：小宏拖进内环、小维被挤到中环，外加一颗本地 Bot。只交主机上的两位。
    await h.state.syncOrbitPins(const [
      OrbitPinChange(
        agentId: 'macro-1',
        fromTrackId: 1,
        toTrackId: 0,
        evicted: false,
        pin: OrbitPin(trackId: 0, pinnedAtMs: 20),
      ),
      OrbitPinChange(
        agentId: 'ops-1',
        fromTrackId: 0,
        toTrackId: 1,
        evicted: true,
        pin: OrbitPin(trackId: 1, pinnedAtMs: 20),
      ),
      OrbitPinChange(
        agentId: 'local-bot',
        fromTrackId: 1,
        toTrackId: 0,
        evicted: false,
        pin: OrbitPin(trackId: 0, pinnedAtMs: 20),
      ),
    ]);
    final sent = h.host.requests.lastWhere((r) => r['type'] == 'set_orbit_pins');
    expect(sent['changes'], [
      {'agent_id': 'macro-1', 'orbit_track': 0, 'orbit_pinned_at': 20},
      {'agent_id': 'ops-1', 'orbit_track': 1, 'orbit_pinned_at': 20},
    ]);
    expect(h.state.manualOrbitPins['macro-1'], const OrbitPin(trackId: 0, pinnedAtMs: 20));
    expect(h.state.manualOrbitPins['ops-1'], const OrbitPin(trackId: 1, pinnedAtMs: 20));

    // 主机拒了：重新拉主机的表盖回去。
    h.host.handlers['set_orbit_pins'] = (_) => throw '找不到员工';
    await h.state.syncOrbitPins(const [
      OrbitPinChange(
        agentId: 'macro-1',
        fromTrackId: 0,
        toTrackId: 2,
        evicted: false,
        pin: OrbitPin(trackId: 2, pinnedAtMs: 30),
      ),
    ]);
    expect(h.state.manualOrbitPins['macro-1'], const OrbitPin(trackId: 0, pinnedAtMs: 5));
    await h.stop(tester);
  });

  testWidgets('旧主机没有星图轨道表：拖好的轨道只留在本机，不发请求', (tester) async {
    final h = staffed();
    await h.savePaired();
    await h.start(tester, size: const Size(390, 844));
    expect(h.state.orbitPinsOnHost, isFalse);
    await h.state.syncOrbitPins(const [
      OrbitPinChange(
        agentId: 'macro-1',
        fromTrackId: 1,
        toTrackId: 0,
        evicted: false,
        pin: OrbitPin(trackId: 0, pinnedAtMs: 20),
      ),
    ]);
    expect(h.host.requests.where((r) => r['type'] == 'set_orbit_pins'), isEmpty);
    await h.stop(tester);
  });

  testWidgets('没有协调员时太阳空着，点开说明怎么配', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester, size: const Size(390, 844));
    await tester.tap(find.text('星图'));
    await settle(tester);
    expect(find.text('幕僚长（空位）'), findsOneWidget);
    expect(find.text('宏观研究员'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('star-\u0000sun')));
    await settle(tester);
    expect(find.textContaining('主机上没有协调员岗位'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('搜索和岗位筛选、星图参数', (tester) async {
    final h = staffed();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.text('星图'));
    await settle(tester);
    expect(find.text('全部 (3)'), findsOneWidget);
    expect(find.text('运维测试 (1)'), findsOneWidget);
    await tester.enterText(find.byType(TextField).first, '小维');
    await settle(tester);
    expect(find.byTooltip('清除搜索'), findsOneWidget);
    await tester.tap(find.text('星图参数'));
    await settle(tester);
    expect(find.text('公转动画'), findsOneWidget);
    await tester.tap(find.text('重新排布'));
    await settle(tester);
    await h.stop(tester);
  });

  testWidgets('员工面板写上主机按员工记的账和他拿到的能力（m2-spec D-53）', (tester) async {
    Sizes.shellMin = 980;
    final h = staffed();
    Map<String, Object?> usage(int prompt, int completion) => {
      'prompt_tokens': prompt,
      'completion_tokens': completion,
      'cached_tokens': 0,
      'cache_write_tokens': 0,
    };
    h.host.handlers.addAll({
      'list_agents': (_) => [
        {
          'id': 'coord-1',
          'role': 'coordinator',
          'name': '小协',
          'tools_enabled': true,
          'engine_kind': 'codex',
          'mcp_servers': ['macro-data', 'tcms'],
        },
        {'id': 'macro-1', 'role': 'macro', 'name': '小宏'},
        {'id': 'ops-1', 'role': 'ops', 'name': '小维'},
      ],
      'spend_today': (_) => {
        'date': '2026-11-29',
        'roles': {'coordinator': 0.05},
        'routing_usd': 0.0,
        'tokens': {'coordinator': usage(3000, 200)},
        'routing_tokens': usage(0, 0),
        'by_agent': {
          'coord-1': {'usd': 0.042, 'tokens': usage(2500, 150)},
        },
      },
    });
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    await tester.tap(find.byKey(const ValueKey('sun')));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('展开员工详情'));
    await tester.pumpAndSettle();
    expect(find.text('本人今天花费'), findsOneWidget);
    expect(find.text('输入 2500 · 输出 150'), findsOneWidget);
    expect(find.text('shell 和文件工具 · 外部引擎 codex · MCP：macro-data、tcms'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('宽窗口新外壳：点太阳滑上来幕僚长的面板，内容和原来星图的气泡一样，[[关联]] 能换人', (tester) async {
    Sizes.shellMin = 980;
    final h = staffed();
    h.host.handlers.addAll({
      'who_am_i': (_) => {
        'device': {
          'id': 'd1',
          'name': '张三的 Mac',
          'scope': 'admin',
          'paired_at_ms': 1000,
          'last_seen_ms': 2000,
          'online': true,
        },
        'scope': 'admin',
      },
      'list_reports': (_) => [
        {'agent_id': 'ops-1', 'path': 'reports/2026-11-25-巡检.md', 'bytes': 64, 'modified_ms': 3000},
      ],
      'read_report': (req) => {
        'agent_id': 'ops-1',
        'path': req['path'],
        'text': '# 巡检报告\n一切正常。',
        'modified_ms': 3000,
        'truncated': false,
      },
      'set_schedule_enabled': (_) => <Object>[],
      'list_schedules': (_) => [
        {
          'spec': {
            'id': 'morning-ops',
            'description': '每日巡检',
            'cron': '0 9 * * *',
            'utc_offset': '+08:00',
            'to': {'role': 'ops', 'agent': 'ops-1', 'escalate': false},
            'text': '跑一遍健康检查',
            'enabled': true,
          },
          'next_run_ms': 4000,
          'last_run': null,
        },
      ],
      'update_task': (req) => {
        'id': 'k1',
        'title': '数据管道升级',
        'description': '',
        'status': req['status'],
        'role': 'ops',
        'assignee': 'ops-1',
        'thread_id': 'tops',
        'origin_thread_id': null,
        'result': null,
        'depth': 1,
        'created_by': {'kind': 'human', 'name': '张三'},
        'created_at_ms': 1,
        'updated_at_ms': 3,
        'due_ms': null,
      },
    });
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 860));
    final sun = find.byKey(const ValueKey('sun'));
    await tester.tap(sun);
    await tester.pumpAndSettle();
    // 点太阳是幕僚长的 dusk bot 式界面：左栏它的对话，中间对话，右栏详情（概况是原来星图气泡的内容）。
    expect(find.byType(AgentPanel), findsOneWidget);
    expect(find.text('小协的对话'), findsOneWidget);
    expect(find.byType(ThreadView), findsOneWidget);
    // 单员工面板里的输入框不显示多余的“发给谁”下拉框，且右栏默认收起。
    expect(find.descendant(of: find.byType(Composer), matching: find.byType(DropdownButton<String?>)), findsNothing);
    expect(find.byType(AgentSheetContent), findsNothing);
    // 手动展开右栏后查看概况，且后续切换员工会记住本次会话的展开状态。
    await tester.tap(find.byTooltip('展开员工详情'));
    await tester.pumpAndSettle();
    expect(find.byType(AgentSheetContent), findsOneWidget);
    expect(find.text('幕僚长在中心，统筹派活。'), findsOneWidget);
    expect(find.text('为什么这么大'), findsOneWidget);
    expect(find.text('模型'), findsOneWidget);
    expect(find.text('今日缓存命中'), findsOneWidget);
    // 待办、任务、岗位这些不在这里。
    expect(find.byKey(const ValueKey('panel-section-inbox')), findsNothing);

    // [[关联]] 点了换成那位员工：小宏在问你，审批卡片直接嵌在对话流里（右栏不再重复画一份）。
    await tester.tap(find.text('[[小宏]]'));
    await tester.pumpAndSettle();
    expect(find.text('小宏的对话'), findsOneWidget);
    expect(find.text('为什么在这条轨道上'), findsOneWidget);
    expect(find.textContaining('在问你：'), findsWidgets);
    expect(find.byType(ApprovalCard), findsOneWidget);
    expect(find.descendant(of: find.byType(ThreadView), matching: find.byType(ApprovalCard)), findsOneWidget);
    expect(find.byKey(const ValueKey('agent-thread-tq')), findsOneWidget);
    expect(h.state.threadId, 'tq');
    // 看的不是幕僚长，太阳不算选中。
    expect(tester.widget<CelestialBody>(sun).selected, isFalse);

    // 右栏另外两页：在做什么、高级。
    await tester.tap(find.byKey(const ValueKey('agent-tab-doing')));
    await tester.pumpAndSettle();
    expect(find.text('手上的任务'), findsOneWidget);
    expect(find.text('最近报告'), findsOneWidget);
    expect(find.byKey(const ValueKey('agent-new-task')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('agent-tab-advanced')));
    await tester.pumpAndSettle();
    expect(find.textContaining('ip.yaml'), findsOneWidget);
    // 管理权限：高级页能在线改岗位和员工（D-42、D-44）。
    expect(find.byKey(const ValueKey('advanced-edit-agent')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('advanced-edit-role')));
    await tester.pumpAndSettle();
    expect(find.text('编辑岗位 macro'), findsOneWidget);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(find.text('编辑岗位 macro'), findsNothing);

    // 左栏“新对话”：开一个发给小宏的新对话。
    await tester.tap(find.byKey(const ValueKey('agent-new-chat')));
    await tester.pumpAndSettle();
    expect(h.state.threadId, isNull);
    expect(h.state.currentAgent, 'macro-1');

    // 右下角“面板”里点员工，也换成那位员工的界面：管理员能看到它的定时任务、任务改状态、最近报告。
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('panel-bubble')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('panel-agent-ops-1')));
    await tester.pumpAndSettle();
    expect(find.text('小维的对话'), findsOneWidget);
    expect(find.byKey(const ValueKey('agent-thread-tops')), findsOneWidget);
    // 概况里有属于小维的定时任务。
    expect(find.text('每日巡检'), findsOneWidget);
    expect(find.byKey(const ValueKey('agent-schedule-run-morning-ops')), findsOneWidget);
    // 能在这里停用、编辑（D-46）。
    expect(find.byKey(const ValueKey('agent-schedule-edit-morning-ops')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('agent-schedule-enabled-morning-ops')));
    await tester.pumpAndSettle();
    final toggle = h.host.requests.lastWhere((r) => r['type'] == 'set_schedule_enabled');
    expect(toggle, containsPair('schedule_id', 'morning-ops'));
    expect(toggle, containsPair('enabled', false));

    // “在做什么”里可以直接改任务状态、打开这位员工的报告。
    await tester.tap(find.byKey(const ValueKey('agent-tab-doing')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('agent-task-status-k1')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('已完成').last);
    await tester.pumpAndSettle();
    final upd = h.host.requests.lastWhere((r) => r['type'] == 'update_task');
    expect(upd['task_id'], 'k1');
    expect(upd['status'], 'done');

    await tester.tap(find.byKey(const ValueKey('agent-report-reports/2026-11-25-巡检.md')));
    await tester.pumpAndSettle();
    expect(find.text('一切正常。'), findsOneWidget);

    // 关掉报告弹窗后测试窗顶横排星球无缝切换 + 星球形态图鉴。
    await tester.tap(find.byTooltip('关闭'));
    await tester.pumpAndSettle();
    final macroPlanet = find.byKey(const ValueKey('planet-macro-1'));
    final opsPlanet = find.byKey(const ValueKey('planet-ops-1'));
    expect(macroPlanet, findsOneWidget);
    expect(opsPlanet, findsOneWidget);
    final openSheet = tester.getRect(find.byType(AgentPanel));
    expect(tester.getRect(macroPlanet).bottom, lessThanOrEqualTo(openSheet.top));
    expect(tester.getRect(opsPlanet).bottom, lessThanOrEqualTo(openSheet.top));
    await tester.tap(macroPlanet);
    await tester.pumpAndSettle();
    expect(find.text('小宏的对话'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(AgentPanel), findsNothing);
    await tester.tap(find.byKey(const ValueKey('create-bot-bubble')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('create-bot-modal')), findsOneWidget);
    expect(find.byKey(const ValueKey('create-bot-celestial-ringed')), findsOneWidget);
    expect(find.byKey(const ValueKey('create-bot-celestial-banded')), findsOneWidget);
    expect(find.byKey(const ValueKey('create-bot-celestial-oceanic')), findsOneWidget);
    expect(find.byKey(const ValueKey('create-bot-celestial-star')), findsOneWidget);
    expect(find.byKey(const ValueKey('create-bot-celestial-sun')), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('create-bot-modal')), findsNothing);
    await h.stop(tester);
  });
}
