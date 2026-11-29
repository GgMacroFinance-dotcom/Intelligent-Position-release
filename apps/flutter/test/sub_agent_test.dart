import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/agent_panel.dart';
import 'package:ip_app/src/ui/shell/sub_agent.dart';
import 'package:ip_app/src/ui/shell/sub_agent_panel.dart';

import 'harness.dart';

class _RecordingSubAgentSyncPort implements SubAgentSyncPort {
  final spawned = <SubAgentRecord>[];
  final updated = <SubAgentRecord>[];
  final steered = <(String, String)>[];
  final removed = <String>[];
  final paused = <(String, bool)>[];

  @override
  Future<void> syncSpawned(SubAgentRecord subAgent) async => spawned.add(subAgent);

  @override
  Future<void> syncUpdated(SubAgentRecord subAgent) async => updated.add(subAgent);

  @override
  Future<void> syncSteered(String subAgentId, String instruction) async => steered.add((subAgentId, instruction));

  @override
  Future<void> syncRemoved(String subAgentId) async => removed.add(subAgentId);

  @override
  Future<void> syncPaused(String subAgentId, {required bool paused}) async => this.paused.add((subAgentId, paused));
}

void main() {
  test('SubAgentRecord Wire 载荷与 AppState 本地小兵 CRUD / 级联暂停 / 预留同步端口契约完备', () {
    final h = Harness();
    final port = _RecordingSubAgentSyncPort();
    h.state.subAgentSyncPort = port;

    final worker = h.state.createSubAgent(
      const CreateSubAgentDraft(
        parentAgentId: 'alpha',
        name: '财报摘录兵',
        charm: StoneCharmStyle.crescent,
        tone: StoneCharmTone.gold,
        specialty: '核验同比口径与附注页码',
        lifecycle: SubAgentLifecycle.persistent,
        model: 'openai/gpt-6-mini',
        tools: true,
      ),
      nowMs: 1000,
    );

    expect(h.state.subAgentsForParent('alpha').length, 1);
    expect(port.spawned.single.id, worker.id);

    final wire = worker.toPlannedWireJson();
    expect(wire['type'], 'spawn_sub_agent');
    expect(wire['parent_agent_id'], 'alpha');
    expect(wire['agent_tier'], 'worker');
    expect(wire['lifecycle'], 'persistent');
    expect(wire['charm_style'], 'crescent');
    expect(wire['charm_tone'], 'gold');
    expect(StoneCharmTone.fromWire('gold'), StoneCharmTone.gold);
    expect(wire['model'], 'openai/gpt-6-mini');
    expect(wire['inherit_parent_budget'], isTrue);
    expect(StoneCharmStyle.crescent.label, '石弯月');
    expect(StoneCharmStyle.starlet.label, '胖石星');
    expect(StoneCharmStyle.comet.label, '石彗星');
    expect(StoneCharmStyle.cloud.label, '石小云');
    expect(StoneCharmStyle.values.every((s) => s.label.length == 3), isTrue);
    expect(StoneCharmStyle.fromWire('comet'), StoneCharmStyle.comet);
    expect(StoneCharmStyle.fromWire('cloud'), StoneCharmStyle.cloud);
    expect(StoneCharmStyle.fromWire('pebble_moon'), StoneCharmStyle.cloud);

    final temp = h.state.createSubAgent(
      const CreateSubAgentDraft(
        parentAgentId: 'alpha',
        name: '临时速查分身',
        charm: StoneCharmStyle.comet,
        lifecycle: SubAgentLifecycle.ephemeral,
      ),
      nowMs: 2000,
    );
    expect(temp.status, SubAgentStatus.running);

    // 人类隔离插话纠偏
    h.state.steerSubAgent(worker.id, '先核对 Q4 现金流表', nowMs: 3000);
    final afterSteer = h.state.subAgentById(worker.id)!;
    expect(afterSteer.status, SubAgentStatus.running);
    expect(afterSteer.steps.any((s) => s.kind == SubAgentStepKind.humanSteer && s.detail == '先核对 Q4 现金流表'), isTrue);
    expect(port.steered.single, (worker.id, '先核对 Q4 现金流表'));

    // 组长级联暂停：同组全部活跃小兵均转为 paused
    h.state.stopSubAgentsForLead('alpha');
    expect(h.state.subAgentById(worker.id)!.status, SubAgentStatus.paused);
    expect(h.state.subAgentById(temp.id)!.status, SubAgentStatus.paused);

    // 单兵恢复不影响同组另一名小兵（单兵隔离）
    h.state.toggleSubAgentPause(worker.id);
    expect(h.state.subAgentById(worker.id)!.status, SubAgentStatus.running);
    expect(h.state.subAgentById(temp.id)!.status, SubAgentStatus.paused);

    // 解散移除
    h.state.removeSubAgent(temp.id);
    expect(h.state.subAgentsForParent('alpha').map((e) => e.id).toList(), [worker.id]);
    expect(port.removed, [temp.id]);
  });

  testWidgets('Q2 甲 + 方案 1 + Q4 石雕卫星：静息无字绕行、悬停舒展显名、直点进小兵三栏窗、插话纠偏与跨 980px 保留', (tester) async {
    final h = Harness();
    final port = _RecordingSubAgentSyncPort();
    h.state.subAgentSyncPort = port;
    h.host.handlers['list_roles'] = (_) => [
      {
        'id': 'coordinator',
        'name': '协调员',
        'description': '统筹',
        'model': {'default': 'openai/gpt-6-astra', 'escalate': null},
        'budget_per_day_usd': 10.0,
      },
      {
        'id': 'research',
        'name': '研究',
        'description': '研报',
        'model': {'default': 'openai/gpt-6-luna', 'escalate': null},
        'budget_per_day_usd': 4.0,
      },
    ];
    h.host.handlers['list_agents'] = (_) => [
      {'id': 'chief', 'role': 'coordinator', 'name': '小协'},
      {'id': 'alpha', 'role': 'research', 'name': '小研'},
    ];
    h.host.handlers['list_approvals'] = (_) => const <Object>[];

    // 预置一名带折叠工具动作的常驻石雕月牙小兵
    h.state.seedDemoSubAgents(const [(agentId: 'alpha', agentName: '小研')], nowMs: 1700000000000);
    final subs = h.state.subAgentsForParent('alpha');
    expect(subs.length, 3);
    final firstSub = subs.first;

    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));

    // 1. 静息态（Q2 = 甲）：石雕小兵卫星在轨绕行，但天穹上不出现卫星文字标签，保持天穹极简干净
    final orbFinder = find.byKey(ValueKey('subagent-orb-${firstSub.id}'));
    expect(orbFinder, findsOneWidget);
    expect(find.byKey(ValueKey('subagent-label-${firstSub.id}')), findsNothing);

    // 2. 悬停组长行星：副轨道舒展并浮现小兵名称胶囊
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.byKey(const ValueKey('planet-alpha'))));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 260));
    expect(find.byKey(ValueKey('subagent-label-${firstSub.id}')), findsOneWidget);

    // 3. 直接点击天穹上的石雕月牙卫星 -> 原位打开该小兵面板，右栏默认先收起，切栏按钮紧贴中间顶栏最右侧
    await tester.tap(orbFinder);
    await tester.pumpAndSettle();
    expect(find.byType(AgentPanel), findsOneWidget);
    expect(find.byType(SubAgentPanel), findsOneWidget);
    expect(find.byKey(ValueKey('subagent-panel-${firstSub.id}')), findsOneWidget);
    expect(find.byKey(const ValueKey('subagent-tab-overview')), findsNothing);
    final panelRect = tester.getRect(find.byKey(ValueKey('subagent-panel-${firstSub.id}')));
    final toggleRect = tester.getRect(find.byTooltip('展开小兵详情'));
    expect(panelRect.right - toggleRect.right, lessThan(24.0));

    // 4. 折叠工具记录（ActivityRun 风格）：默认收起，点开后展示具体工具步骤
    final toolToggle = find.byKey(ValueKey('subagent-activity-toggle-${firstSub.id}'));
    expect(toolToggle, findsOneWidget);
    expect(find.text('已完成公告目录索引，提取营收与毛利率对照表。'), findsNothing);
    await tester.tap(toolToggle);
    await tester.pumpAndSettle();
    expect(find.text('已完成公告目录索引，提取营收与毛利率对照表。'), findsOneWidget);

    // 5. 隔离插话纠偏：直接向小兵发送约束，记录到小兵执行流并触发同步端口
    await tester.enterText(find.byKey(const ValueKey('subagent-steer-input')), '重点核查毛利率附注');
    await tester.tap(find.byKey(const ValueKey('subagent-steer-send')));
    await tester.pumpAndSettle();
    expect(find.text('重点核查毛利率附注'), findsOneWidget);
    expect(port.steered.last, (firstSub.id, '重点核查毛利率附注'));

    // 6. 点小兵顶栏形态胶囊捷径直接展开右栏 Inspector，实时切换石雕形态（石弯月 -> 石小云）、材质配色（鎏金 -> 白石）与工具开关
    await tester.tap(find.byKey(const ValueKey('subagent-header-charm-pill')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('subagent-tab-overview')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('subagent-inspector-charm-cloud')));
    await tester.pumpAndSettle();
    expect(h.state.subAgentById(firstSub.id)!.charm, StoneCharmStyle.cloud);

    await tester.tap(find.byKey(const ValueKey('subagent-inspector-tone-stone')));
    await tester.pumpAndSettle();
    expect(h.state.subAgentById(firstSub.id)!.tone, StoneCharmTone.stone);

    await tester.tap(find.byKey(const ValueKey('subagent-tab-advanced')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('subagent-tools-switch')));
    await tester.pumpAndSettle();
    expect(h.state.subAgentById(firstSub.id)!.tools, isFalse);

    // 7. 按 Esc 从小兵面板退回组长三栏窗（不直接关闭大窗），组长左栏显示「麾下小兵」卡片
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(SubAgentPanel), findsNothing);
    expect(find.byType(AgentPanel), findsOneWidget);
    expect(find.byKey(const ValueKey('lead-squad-section-alpha')), findsOneWidget);

    // 8. 在组长左栏点「+ 添小兵」新增一名临时石雕星星小兵，并自动切入该小兵面板
    await tester.tap(find.byKey(const ValueKey('lead-add-subagent-alpha')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('subagent-charm-starlet')));
    await tester.tap(find.byKey(const ValueKey('subagent-tone-gold')));
    await tester.tap(find.byKey(const ValueKey('subagent-lifecycle-ephemeral')));
    await tester.enterText(find.byKey(const ValueKey('subagent-name-input')), '复核星');
    await tester.tap(find.byKey(const ValueKey('subagent-create-submit')));
    await tester.pumpAndSettle();

    final created = h.state.subAgentsForParent('alpha').last;
    expect(created.name, '复核星');
    expect(created.charm, StoneCharmStyle.starlet);
    expect(created.tone, StoneCharmTone.gold);
    expect(created.lifecycle, SubAgentLifecycle.ephemeral);
    expect(find.byKey(ValueKey('subagent-panel-${created.id}')), findsOneWidget);

    // 9. 点左栏「返回组长」再测试级联「全停」
    await tester.tap(find.byKey(const ValueKey('subagent-back-to-lead')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('lead-stop-subagents-alpha')));
    await tester.pumpAndSettle();
    expect(h.state.subAgentsForParent('alpha').every((s) => !s.status.isActive), isTrue);

    // 10. 跨 980px 窗口缩放后完整保留所有石雕小兵配置
    tester.view.physicalSize = const Size(820, 800);
    await tester.pumpAndSettle();
    tester.view.physicalSize = const Size(1280, 800);
    await tester.pumpAndSettle();
    expect(h.state.subAgentsForParent('alpha').any((s) => s.name == '复核星'), isTrue);

    await h.stop(tester);
  });
}
