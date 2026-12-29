import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/progress.dart';
import 'package:ip_app/src/protocol/models.dart';
import 'package:ip_app/src/star_map.dart';
import 'package:ip_app/src/ui/shell/celestial_body.dart';
import 'package:ip_app/src/ui/shell/stone_charm.dart';
import 'package:ip_app/src/ui/shell/sub_agent.dart';
import 'package:ip_app/src/ui/shell/task_progress.dart';
import 'package:ip_app/src/ui/shell/task_progress_hud.dart';

import 'harness.dart';

BotBody _body(Agent a, Celestial c, {double urgency = 0.6, bool working = true}) => BotBody(
  agent: a,
  celestial: c,
  urgency: urgency,
  importance: 0.6,
  reasons: const [Reason('进行中', 0.6)],
  importanceNotes: const [],
  focusThreadId: null,
  working: working,
);

void main() {
  group('TaskProgressSnapshot 纯逻辑与排序规则', () {
    test('活跃并发任务严格按最新创建优先排在最左侧头位，且自动纳管运行中执行小兵并过滤待审批任务', () {
      const now = 1_764_300_000_000;
      const a1 = Agent(id: 'macro-1', role: 'macro', name: '小宏');
      const a2 = Agent(id: 'ops-1', role: 'ops', name: '小维');
      final bodies = [_body(a1, planets[2], urgency: 0.7), _body(a2, planets[5], urgency: 0.4, working: false)];
      const tasks = [
        Task(
          id: 't-old',
          title: '较早任务',
          description: '',
          status: 'in_progress',
          assignee: 'ops-1',
          createdByName: '我',
          createdAtMs: now - 300_000,
          updatedAtMs: now - 60_000,
        ),
        Task(
          id: 't-new',
          title: '最新派发任务',
          description: '',
          status: 'in_progress',
          assignee: 'macro-1',
          createdByName: '我',
          createdAtMs: now - 10_000,
          updatedAtMs: now - 5_000,
        ),
        Task(
          id: 't-pending-approval',
          title: '已完成待审批不进顶栏',
          description: '',
          status: 'pending_approval',
          assignee: 'macro-1',
          createdByName: '我',
          createdAtMs: now - 2_000,
          updatedAtMs: now - 1_000,
        ),
      ];
      final subAgents = [
        SubAgentRecord(
          id: 'sub-1',
          parentAgentId: 'macro-1',
          name: '检索兵',
          specialty: '拉取原始公告',
          charm: StoneCharmStyle.crescent,
          tone: StoneCharmTone.gold,
          lifecycle: SubAgentLifecycle.persistent,
          status: SubAgentStatus.running,
          currentAction: '核对公告口径',
          createdAtMs: now - 50_000,
          steps: const [
            SubAgentStep(id: 'st-1', title: '拉取 3 份公告', detail: '', atMs: now - 20_000, kind: SubAgentStepKind.tool),
          ],
        ),
      ];

      final snap = TaskProgressSnapshot.collect(
        bodies: bodies,
        roles: const [],
        tasks: tasks,
        agentsWorking: const {'macro-1'},
        schedules: const [],
        subAgents: subAgents,
        nowMs: now,
      );

      expect(snap.activeRuns.length, 3);
      expect(snap.activeRuns[0].title, '最新派发任务');
      expect(snap.activeRuns[1].isSubAgent, isTrue);
      expect(snap.activeRuns[1].subAgentCharm, StoneCharmStyle.crescent);
      expect(snap.activeRuns[1].subAgentTone, StoneCharmTone.gold);
      expect(snap.activeRuns[2].title, '较早任务');
      expect(snap.maxRemainingMinutes, isNotNull);
      expect(snap.topSummaryEta, '3 running');
    });

    test('按实际执行人暂停，不让旧任务和迟到的轮次挤进运行数、待命数和 ETA', () {
      const now = 1764300000000;
      const lead = Agent(id: 'lead', role: 'r', name: '组长');
      final bodies = [_body(lead, planets.first)];
      const sub = SubAgentRecord(
        id: 'sub',
        parentAgentId: 'lead',
        name: '小兵',
        specialty: '',
        charm: StoneCharmStyle.crescent,
        lifecycle: SubAgentLifecycle.persistent,
        status: SubAgentStatus.running,
        currentAction: '检查',
      );
      Task task(String id, String who, String status) => Task(
        id: id,
        title: id,
        description: '',
        status: status,
        assignee: who,
        createdByName: '我',
        createdAtMs: now - 30000,
        updatedAtMs: now - 5000,
      );

      TaskProgressSnapshot collect(Set<String> paused) => TaskProgressSnapshot.collect(
        bodies: bodies,
        roles: const [],
        schedules: const [],
        subAgents: const [sub],
        agentsWorking: const {'lead', 'sub'},
        pausedAgentIds: paused,
        nowMs: now,
        tasks: [
          task('first', 'lead', 'in_progress'),
          task('second', 'lead', 'blocked'),
          task('third', 'sub', 'in_progress'),
        ],
      );
      final one = collect({'lead'});
      expect(one.topSummaryEta, '1 running · 1 paused');
      expect(one.paused['lead']!.runs, hasLength(2));
      expect(one.activeRuns.single.subAgentId, 'sub');
      expect(one.blockedCount, 0);
      expect(one.maxRemainingMinutes, one.activeRuns.single.etaMinutes);
      final both = collect({'lead', 'sub'});
      expect(both.topSummaryEta, '2 paused');
      expect(both.activeRuns, isEmpty);
      expect(both.maxRemainingMinutes, isNull);
      expect(both.soonestRemainingMinutes, isNull);
      final groups = both.squadGroups(leadBodies: bodies, roles: const [], subAgents: const [sub]);
      expect(groups.active, isEmpty);
      expect(groups.standby, isEmpty);
      final onlySub = collect({'sub'});
      expect(onlySub.topSummaryEta, '1 active · 1 blocked · 1 paused');
      expect(onlySub.paused['sub']!.leadId, 'lead');
      expect(
        onlySub.squadGroups(leadBodies: bodies, roles: const [], subAgents: const [sub]).active.single.idleSubAgents,
        0,
      );
      expect(collect({}).topSummaryEta, '2 active · 1 blocked');
    });

    test('解析 5 段 cron 时刻并按日内先后排序固定例行', () {
      expect(parseCronDailyTime('0 8 * * *').label, '08:00');
      expect(parseCronDailyTime('30 9 * * 1-5').label, '09:30');
      expect(parseCronDailyTime('0 23 * * *').minutesOfDay, 23 * 60);
      expect(formatEtaShort(14), '~14m');
      expect(formatEtaShort(80), '~1h20m');
      expect(formatEtaEnglish(1), '<1 min left');
      expect(formatEtaEnglish(14), '~14 min left');
      expect(formatEtaEnglish(80), '~1h 20m left');
      expect(formatEtaRemaining(1), '<1 min');
      expect(formatEtaRemaining(14), '~14 min');
      expect(formatEtaRemaining(80), '~1h 20m');
      expect(formatEtaLong(14), '还剩 ~14 分钟');

      const now = 1_764_300_000_000;
      final snap = TaskProgressSnapshot.collect(
        bodies: const [],
        roles: const [],
        tasks: const [],
        agentsWorking: const {},
        schedules: const [
          Schedule(
            id: 'nightly',
            description: '每日晚报',
            cron: '0 23 * * *',
            utcOffset: '+08:00',
            text: '晚报',
            enabled: true,
          ),
          Schedule(
            id: 'morning',
            description: '早巡检',
            cron: '0 8 * * *',
            utcOffset: '+08:00',
            text: '巡检',
            enabled: true,
            lastRun: LastRun(atMs: now - 60_000, ok: true, detail: '正常'),
          ),
        ],
        subAgents: const [],
        nowMs: now,
      );

      expect(snap.routines.map((r) => r.id).toList(), ['morning', 'nightly']);
      expect(snap.routines.first.status, RoutineStatus.done);
      expect(snap.routines.last.status, RoutineStatus.upcoming);
      expect(snap.doneRoutineCount, 1);
      expect(snap.enabledRoutineCount, 2);
      expect(snap.topSummaryEta, 'next 23:00');
    });
  });

  group('主机的进度字段（m2-spec D-48）', () {
    const now = 1_764_300_000_000;
    const ops = Agent(id: 'ops-1', role: 'ops', name: '小维');

    ProgressEstimate est({required String title, String? scheduleId, int startedMs = now - 120_000}) =>
        ProgressEstimate(
          isTask: false,
          threadId: 'th-1',
          taskId: null,
          title: title,
          phase: ProgressPhase.working,
          startedMs: startedMs,
          stepsDone: 1,
          stepsExpected: 3,
          fraction: 0.3,
          etaMs: null,
          etaLateMs: null,
          samples: 4,
          basis: '',
          scheduleId: scheduleId,
        );

    test('例行的均耗、今天的运行用主机给的；旧主机退回上一次运行，不编用时', () {
      final snap = TaskProgressSnapshot.collect(
        bodies: const [],
        roles: const [],
        tasks: const [],
        agentsWorking: const {},
        schedules: const [
          Schedule(
            id: 'morning',
            description: '早巡检',
            cron: '0 8 * * *',
            utcOffset: '+08:00',
            text: '巡检',
            enabled: true,
            avgDurationMs: 10 * 60_000,
            todayRuns: [LastRun(atMs: now - 60_000, ok: true, detail: 'th-9', durationMs: 7 * 60_000)],
          ),
          Schedule(
            id: 'noon',
            description: '午间检查',
            cron: '0 12 * * *',
            utcOffset: '+08:00',
            text: '检查',
            enabled: true,
            todayRuns: [LastRun(atMs: now - 30_000, ok: true, detail: 'th-8', running: true)],
          ),
          // 主机按定时任务的时区说今天还没跑：本机看着是今天的上一次运行也不算。
          Schedule(
            id: 'nightly',
            description: '晚报',
            cron: '0 23 * * *',
            utcOffset: '+08:00',
            text: '晚报',
            enabled: true,
            lastRun: LastRun(atMs: now - 60_000, ok: true, detail: 'th-7'),
            todayRuns: [],
          ),
          // 旧主机：没有 today_runs、没有用时。
          Schedule(
            id: 'legacy',
            description: '旧主机的例行',
            cron: '30 9 * * *',
            utcOffset: '+08:00',
            text: '旧',
            enabled: true,
            lastRun: LastRun(atMs: now - 60_000, ok: true, detail: 'th-6'),
          ),
        ],
        subAgents: const [],
        nowMs: now,
      );
      DailyRoutineItem r(String id) => snap.routines.firstWhere((x) => x.id == id);
      expect(r('morning').status, RoutineStatus.done);
      expect(r('morning').avgMinutes, 10);
      expect(r('morning').lastDurationMinutes, 7);
      expect(r('morning').detail, '今日已完成（用时 7m）');
      expect(r('noon').status, RoutineStatus.running);
      expect(r('noon').avgMinutes, isNull);
      expect(r('nightly').status, RoutineStatus.upcoming);
      expect(r('legacy').status, RoutineStatus.done);
      expect(r('legacy').avgMinutes, isNull);
      expect(r('legacy').lastDurationMinutes, isNull);
      expect(r('legacy').detail, '今日已完成');
    });

    test('受阻了多久按主机记的受阻时刻算（换成本机时钟），旧主机退回最后更新时间', () {
      // 主机的时钟比这台设备快 49 秒。
      final board = ProgressBoard(hostNowMs: now + 49_000, receivedAtMs: now, agents: const {}, attention: const []);
      final snap = TaskProgressSnapshot.collect(
        bodies: [_body(ops, planets[5])],
        roles: const [],
        tasks: const [
          Task(
            id: 'b-new',
            title: '主机记了受阻时刻',
            description: '',
            status: 'blocked',
            assignee: 'ops-1',
            blockedSinceMs: now + 49_000 - 30 * 60_000,
            createdAtMs: now - 3_600_000,
            updatedAtMs: now - 60_000,
          ),
          Task(
            id: 'b-old',
            title: '旧主机',
            description: '',
            status: 'blocked',
            assignee: 'ops-1',
            createdAtMs: now - 3_600_000,
            updatedAtMs: now - 5 * 60_000,
          ),
        ],
        agentsWorking: const {},
        schedules: const [],
        subAgents: const [],
        hostProgress: board,
        nowMs: now,
      );
      TaskProgressItem t(String id) => snap.activeRuns.firstWhere((x) => x.id == 'task:$id');
      expect(t('b-new').blockedMinutes, 30);
      expect(t('b-old').blockedMinutes, 5);
    });

    test('定时任务开的对话画成例行，标题用定时任务的说明，对应的例行标成执行中', () {
      final board = ProgressBoard(
        hostNowMs: now,
        receivedAtMs: now,
        agents: {
          'ops-1': AgentProgress(
            agentId: 'ops-1',
            phase: ProgressPhase.working,
            headline: est(title: '每天早上 8 点巡检一次', scheduleId: 'morning'),
            tasks: const [],
          ),
        },
        attention: const [],
      );
      final snap = TaskProgressSnapshot.collect(
        bodies: [_body(ops, planets[5])],
        roles: const [],
        tasks: const [],
        agentsWorking: const {},
        schedules: const [
          Schedule(
            id: 'morning',
            description: '早巡检',
            cron: '0 8 * * *',
            utcOffset: '+08:00',
            text: '巡检',
            enabled: true,
            todayRuns: [],
          ),
        ],
        subAgents: const [],
        hostProgress: board,
        nowMs: now,
      );
      final run = snap.activeRuns.single;
      expect(run.kind, TaskTrackKind.routine);
      expect(run.scheduleId, 'morning');
      expect(run.title, '早巡检');
      expect(snap.routines.single.status, RoutineStatus.running);

      // 不是定时任务开的：照旧是临时派发，标题用这一轮的。
      final plain = TaskProgressSnapshot.collect(
        bodies: [_body(ops, planets[5])],
        roles: const [],
        tasks: const [],
        agentsWorking: const {},
        schedules: const [],
        subAgents: const [],
        hostProgress: ProgressBoard(
          hostNowMs: now,
          receivedAtMs: now,
          agents: {
            'ops-1': AgentProgress(
              agentId: 'ops-1',
              phase: ProgressPhase.working,
              headline: est(title: '看一下日志'),
              tasks: const [],
            ),
          },
          attention: const [],
        ),
        nowMs: now,
      );
      expect(plain.activeRuns.single.kind, TaskTrackKind.adhoc);
      expect(plain.activeRuns.single.title, '看一下日志');
    });
  });

  group('小组名和小兵进度（m2-spec D-60）', () {
    const now = 1_764_300_000_000;
    const lead = Agent(id: 'lead-1', role: 'macro', name: '小宏');
    const other = Agent(id: 'ops-1', role: 'ops', name: '小维');
    const roles = [
      Role(id: 'macro', name: '宏观研究', squadName: '宏观一组', description: ''),
      Role(id: 'ops', name: '运维测试', description: ''),
    ];
    SubAgentRecord sub(String id, {SubAgentStatus status = SubAgentStatus.idle}) => SubAgentRecord(
      id: id,
      parentAgentId: 'lead-1',
      name: '检索兵$id',
      specialty: '拉取原始公告',
      charm: StoneCharmStyle.crescent,
      tone: StoneCharmTone.gold,
      lifecycle: SubAgentLifecycle.ephemeral,
      status: status,
      currentAction: '',
      createdAtMs: now - 50_000,
    );
    ProgressEstimate est({required bool isTask, String? taskId, double fraction = 0.5}) => ProgressEstimate(
      isTask: isTask,
      threadId: 'th-$taskId',
      taskId: taskId,
      title: isTask ? '拉公告' : '这一轮',
      phase: ProgressPhase.working,
      startedMs: now - 60_000,
      stepsDone: 2,
      stepsExpected: 4,
      fraction: fraction,
      etaMs: now + 4 * 60_000,
      etaLateMs: null,
      samples: 3,
      basis: '按检索兵最近 3 个任务估算',
    );

    test('小兵的任务和正在做的一轮挂在组长名下，进度用主机的；主机说没在做的不编', () {
      final board = ProgressBoard(
        hostNowMs: now,
        receivedAtMs: now,
        agents: {
          'sub-a': AgentProgress(
            agentId: 'sub-a',
            phase: ProgressPhase.working,
            headline: est(isTask: true, taskId: 't-sub'),
            tasks: [est(isTask: true, taskId: 't-sub')],
          ),
          'sub-b': AgentProgress(
            agentId: 'sub-b',
            phase: ProgressPhase.working,
            headline: est(isTask: false, fraction: 0.3),
            tasks: const [],
          ),
          // 本机还以为 sub-c 在跑，主机说他闲着。
          'sub-c': const AgentProgress(agentId: 'sub-c', phase: ProgressPhase.idle, headline: null, tasks: []),
        },
        attention: const [],
      );
      final snap = TaskProgressSnapshot.collect(
        bodies: [_body(lead, planets[2]), _body(other, planets[5], working: false)],
        roles: roles,
        tasks: const [
          Task(
            id: 't-sub',
            title: '拉三份公告',
            description: '',
            status: 'in_progress',
            assignee: 'sub-a',
            createdAtMs: now - 60_000,
            updatedAtMs: now - 30_000,
          ),
        ],
        agentsWorking: const {'sub-b'},
        schedules: const [],
        subAgents: [
          sub('sub-a'),
          sub('sub-b'),
          sub('sub-c', status: SubAgentStatus.running),
        ],
        hostProgress: board,
        nowMs: now,
      );
      final taskRun = snap.activeRuns.firstWhere((r) => r.id == 'task:t-sub');
      expect(taskRun.agentId, 'lead-1');
      expect(taskRun.subAgentId, 'sub-a');
      expect(taskRun.isSubAgent, isTrue);
      expect(taskRun.agentName, '检索兵sub-a');
      expect(taskRun.roleLabel, '小宏 麾下小兵');
      expect(taskRun.progress, closeTo(0.5, 0.01));
      expect(taskRun.etaMinutes, 4);
      expect(taskRun.subAgentEphemeral, isTrue);
      final turnRun = snap.activeRuns.firstWhere((r) => r.id == 'turn:sub-b');
      expect(turnRun.agentId, 'lead-1');
      expect(turnRun.subAgentId, 'sub-b');
      expect(turnRun.progress, closeTo(0.3, 0.01));
      expect(snap.activeRuns.where((r) => r.subAgentId == 'sub-c'), isEmpty);

      final squads = snap.squadGroups(
        leadBodies: [_body(lead, planets[2]), _body(other, planets[5], working: false)],
        roles: roles,
        subAgents: [sub('sub-a'), sub('sub-b'), sub('sub-c')],
      );
      final group = squads.active.single;
      expect(group.leadAgentId, 'lead-1');
      expect(group.leadRuns, isEmpty);
      expect(group.subAgentRuns.map((r) => r.subAgentId).toSet(), {'sub-a', 'sub-b'});
      expect(group.idleSubAgents, 1);
      // 岗位写了小组名就用它；没写时用岗位名加“组”。
      expect(group.squadDisplayName, '宏观一组');
      expect(squads.standby.single.squadDisplayName, '运维测试组');
    });
  });

  group('AppState 本地进度与例行闭环', () {
    test('派发任务压入最左、触发例行、解除阻塞与标记完成全链路同步', () async {
      final h = Harness();
      final state = h.state;
      const b0 = Agent(id: 'a0', role: 'macro', name: '小宏');
      const b1 = Agent(id: 'a1', role: 'ops', name: '小维');
      final bodies = [_body(b0, planets[2], urgency: 0.7), _body(b1, planets[5], urgency: 0.5)];

      state.seedDemoTaskProgress(bodies, nowMs: 100_000_000);
      var snap = state.taskProgressSnapshot(bodies: bodies, nowMs: 100_000_000);
      expect(snap.activeRuns.length, 3);
      expect(snap.routines.length, 5);
      expect(snap.doneRoutineCount, 2);

      // 派发新任务：必须立即压入最左侧头位（index 0）。
      state.dispatchLocalProgressTask(
        const CreateTaskProgressDraft(kind: TaskTrackKind.adhoc, title: '紧急核对社融分项', agentId: 'a0', estimatedMinutes: 9),
        bodies: bodies,
        nowMs: 100_100_000,
      );
      snap = state.taskProgressSnapshot(bodies: bodies, nowMs: 100_100_000);
      expect(snap.activeRuns.first.title, '紧急核对社融分项');
      expect(snap.activeForAgent('a0').length, 2);

      // 立即触发一条待触发固定例行：压入最左且对应例行槽变为运行中。
      final nightly = snap.routines.firstWhere((r) => r.id == 'demo-rt-nightly');
      await state.triggerRoutineNow(nightly, nowMs: 100_200_000);
      snap = state.taskProgressSnapshot(bodies: bodies, nowMs: 100_200_000);
      expect(snap.activeRuns.first.title, '每日用量晚报');
      expect(snap.activeRuns.first.kind, TaskTrackKind.routine);
      expect(snap.routines.firstWhere((r) => r.id == 'demo-rt-nightly').status, RoutineStatus.running);

      // 把该例行任务标记完成：例行槽变绿完成、进入今日已完成复盘。
      state.completeLocalProgressRun(snap.activeRuns.first.id, nowMs: 100_500_000);
      snap = state.taskProgressSnapshot(bodies: bodies, nowMs: 100_500_000);
      expect(snap.routines.firstWhere((r) => r.id == 'demo-rt-nightly').status, RoutineStatus.done);
      expect(snap.completedToday.any((c) => c.title == '每日用量晚报'), isTrue);

      // 解除受阻任务。
      expect(snap.topSummaryEta, contains('blocked'));
      final blocked = snap.activeRuns.firstWhere((r) => r.isBlocked);
      state.unblockLocalProgressRun(blocked.id);
      snap = state.taskProgressSnapshot(bodies: bodies, nowMs: 100_600_000);
      expect(snap.blockedCount, 0);
      expect(snap.topSummaryEta, '${snap.activeRuns.length} running');
    });
  });

  group('顶部真实微缩星球/小兵进度条 + 悬停微卡 + 天穹星球悬停 ETA', () {
    testWidgets('顶栏直接渲染微缩 CelestialBody 与 StoneCharm、悬停显微卡且暂不弹出未定稿面板', (tester) async {
      final h = Harness();
      h.host.handlers['list_roles'] = (_) => [
        {
          'id': 'macro',
          'name': '宏观研究',
          'description': '写宏观研报',
          'model': {'default': 'fake/m', 'escalate': null},
          'budget_per_day_usd': null,
        },
        {
          'id': 'ops',
          'name': '运维测试',
          'description': '日常巡检',
          'model': {'default': 'fake/m', 'escalate': null},
          'budget_per_day_usd': null,
        },
      ];
      h.host.handlers['list_agents'] = (_) => [
        {'id': 'macro-1', 'role': 'macro', 'name': '小宏'},
        {'id': 'ops-1', 'role': 'ops', 'name': '小维'},
      ];
      await h.savePaired();
      await h.start(tester, size: const Size(1280, 820));

      final map = buildStarMap(
        agents: h.state.allAgents,
        roles: h.state.allRoles,
        tasks: h.state.tasks,
        approvals: h.state.approvals,
        working: h.state.agentsWorking,
        failures: h.state.agentFailures,
        now: DateTime.now().millisecondsSinceEpoch,
      );
      h.state.seedDemoSubAgents([for (final b in map.bodies) (agentId: b.agent.id, agentName: b.agent.name)]);
      h.state.seedDemoTaskProgress(map.bodies);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));

      // 1. 左上角「待办」右侧单排清透玻璃细轨正常渲染：客观英文状态（N active · M blocked / N running）、无底排例行小棍、绝不折叠 `+N`。
      final hud = find.byKey(const ValueKey('top-task-hud-trigger'));
      final inboxCompact = find.byKey(const ValueKey('inbox-widget-compact'));
      expect(hud, findsOneWidget);
      expect(inboxCompact, findsOneWidget);
      expect(find.byKey(const ValueKey('top-task-hud-eta')), findsOneWidget);
      expect(find.byKey(const ValueKey('top-task-hud-routine-count')), findsNothing);
      expect(find.textContaining('+'), findsNothing);
      expect(find.text('写产品更新公告'), findsNothing);
      expect(find.descendant(of: hud, matching: find.byType(CelestialBody)), findsAtLeastNWidgets(1));
      expect(find.descendant(of: hud, matching: find.byType(StoneCharm)), findsAtLeastNWidgets(1));
      // 全部活跃并发项（含组长与运行中小兵）全部骑在单轨上，无任何折叠，且水平中心彼此错开不重叠。
      final snap = h.state.taskProgressSnapshot(bodies: [?map.chief, ...map.bodies]);
      expect(snap.topSummaryEta, '${snap.activeRuns.length - snap.blockedCount} active · ${snap.blockedCount} blocked');
      expect(find.text(snap.topSummaryEta, findRichText: true), findsOneWidget);
      final centers = <double>[];
      for (final run in snap.activeRuns) {
        final actorFinder = find.byKey(ValueKey('top-task-actor-${run.id}'));
        expect(actorFinder, findsOneWidget);
        centers.add(tester.getCenter(actorFinder).dx);
      }
      centers.sort();
      for (var i = 1; i < centers.length; i++) {
        expect(centers[i] - centers[i - 1], greaterThan(10.0));
      }

      // 进度条按窗口宽度自适应舒展（1280px 下 44% 约 563px + 右侧客观英文状态），贴在待办右侧不重叠且绝不溢出右边界；
      // 展开待办时整体平滑右让 80px（276 -> 356）、收起后平滑归位。
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      final compactRect = tester.getRect(inboxCompact);
      final hudRectCollapsed = tester.getRect(hud);
      expect(hudRectCollapsed.left, greaterThanOrEqualTo(compactRect.right + 60));
      expect(hudRectCollapsed.width, greaterThan(540.0));
      expect(hudRectCollapsed.right, lessThan(1280.0 - 16.0));

      await tester.tap(inboxCompact);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      final expandedInbox = find.byKey(const ValueKey('inbox-widget-expanded'));
      expect(expandedInbox, findsOneWidget);
      final expandedRect = tester.getRect(expandedInbox);
      final hudRectExpanded = tester.getRect(hud);
      expect(hudRectExpanded.left, closeTo(hudRectCollapsed.left + 80.0, 2.0));
      expect(hudRectExpanded.left, greaterThanOrEqualTo(expandedRect.right + 60));
      expect(hudRectExpanded.right, lessThan(1280.0 - 16.0));

      await tester.tap(find.byKey(const ValueKey('inbox-widget-close')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      final hudRectRestored = tester.getRect(hud);
      expect(hudRectRestored.left, closeTo(hudRectCollapsed.left, 2.0));

      // 2. 鼠标悬停到骑轨上的组长星球，浮出 Liquid Glass 详情微卡。
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      final firstSeg = find.byKey(const ValueKey('top-task-seg-demo-run-draft'));
      expect(firstSeg, findsOneWidget);
      await mouse.moveTo(tester.getCenter(firstSeg));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 180));
      expect(find.byKey(const ValueKey('hud-hover-task-demo-run-draft')), findsOneWidget);
      expect(find.text('写产品更新公告'), findsOneWidget);

      // 3. 点击顶部进度条原地替换为等宽「小组进程」下拉卷帘：左缘与总宽严格等于顶条、顶缘齐平待办、绝不越界压到待办；
      //    内含紧凑星轨长廊、统一跨度伴飞小兵、接下来今日日程与底部收起拉手。
      await mouse.moveTo(Offset.zero);
      await tester.pump(const Duration(milliseconds: 180));
      final barRectBefore = tester.getRect(hud);
      await tester.tap(hud);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 280));
      final panelFinder = find.byKey(const ValueKey('squad-progress-panel'));
      expect(panelFinder, findsOneWidget);
      // 原地替换：展开态收起态进度条不再重复挂在上面。
      expect(hud, findsNothing);
      final panelRect = tester.getRect(panelFinder);
      expect(panelRect.left, closeTo(barRectBefore.left, 2.0));
      expect(panelRect.width, closeTo(barRectBefore.width, 4.0));
      expect(panelRect.top, closeTo(16.0, 1.0));
      expect(panelRect.left, greaterThanOrEqualTo(compactRect.right + 60));
      expect(find.text('小组进程'), findsOneWidget);
      expect(find.text('0%'), findsNothing);
      expect(find.text('50%'), findsNothing);
      expect(find.text('100%'), findsNothing);
      expect(find.byKey(const ValueKey('squad-card-macro-1')), findsOneWidget);
      expect(find.textContaining('宏观研究组', findRichText: true), findsAtLeastNWidgets(1));
      expect(find.textContaining('写产品更新公告', findRichText: true), findsAtLeastNWidgets(1));
      expect(find.textContaining('~14 min left', findRichText: true), findsAtLeastNWidgets(1));
      expect(find.text('接下来 · 今日日程'), findsOneWidget);
      expect(find.text('17:00'), findsOneWidget);
      expect(find.text('23:00'), findsOneWidget);
      expect(find.byKey(const ValueKey('progress-panel-handle')), findsOneWidget);
      expect(find.textContaining('预计 '), findsNothing);

      // 点顶栏收起按钮卷回成原顶部进度条。
      await tester.tap(find.byKey(const ValueKey('progress-panel-close')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
      expect(panelFinder, findsNothing);
      expect(hud, findsOneWidget);

      // 再点开后点击底部拉手卷回。
      await tester.tap(hud);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 280));
      expect(panelFinder, findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('progress-panel-handle')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
      expect(panelFinder, findsNothing);

      // 再点开并点击组内执行小兵，收起卷帘并直达该小兵三栏工作窗。
      await tester.tap(hud);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 280));
      final subRow = find.byKey(const ValueKey('squad-sub-sub:demo-sub-macro-1-1'));
      expect(subRow, findsOneWidget);
      await tester.tap(subRow);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 260));
      expect(panelFinder, findsNothing);
      expect(find.text('检索兵'), findsAtLeastNWidgets(1));

      // 收起三栏窗回到天穹。
      await tester.tapAt(const Offset(10, 10));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));

      // 4. 鼠标悬停到天穹上的「小宏」星球，浮出星球多任务并发 ETA 卡。
      final planet = find.byKey(const ValueKey('planet-macro-1'));
      expect(planet, findsOneWidget);
      await mouse.moveTo(tester.getCenter(planet));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 180));
      expect(find.byKey(const ValueKey('planet-hover-eta-macro-1')), findsOneWidget);
      expect(find.text('写产品更新公告'), findsOneWidget);

      await h.stop(tester);
    });

    testWidgets('MiniaturizedActorBadge 同时支持真实微缩行星与石雕小兵渲染', (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: Row(
              children: [
                MiniaturizedActorBadge(celestial: CelestialStyle.oceanic, size: 21, frozen: true),
                MiniaturizedActorBadge(celestial: CelestialStyle.ringed, size: 21, highlighted: true, frozen: true),
                MiniaturizedActorBadge(
                  celestial: CelestialStyle.oceanic,
                  size: 21,
                  subAgentCharm: StoneCharmStyle.crescent,
                  subAgentTone: StoneCharmTone.gold,
                ),
                MiniaturizedActorBadge(
                  celestial: CelestialStyle.ringed,
                  size: 21,
                  subAgentCharm: StoneCharmStyle.cloud,
                  subAgentTone: StoneCharmTone.stone,
                  blocked: true,
                ),
              ],
            ),
          ),
        ),
      );
      expect(find.byType(CelestialBody), findsNWidgets(2));
      expect(find.byType(StoneCharm), findsNWidgets(2));
    });

    test('接入主机 list_progress（ProgressBoard）时优先消费服务端真实进度、步数、ETA 与断线在途轮次', () {
      const hostNow = 1_764_300_000_000;
      const deviceNow = hostNow + 60_000; // 模拟主机与设备 1 分钟时钟差
      const a1 = Agent(id: 'macro-1', role: 'macro', name: '小宏');
      const a2 = Agent(id: 'ops-1', role: 'ops', name: '小维');
      final bodies = [_body(a1, planets[2]), _body(a2, planets[5], working: false)];
      const tasks = [
        Task(
          id: 't-cpi',
          title: '整理 CPI 点评',
          description: '',
          status: 'in_progress',
          role: 'macro',
          assignee: 'macro-1',
          threadId: 'th-cpi',
          createdAtMs: hostNow - 600_000,
          updatedAtMs: hostNow - 60_000,
        ),
      ];
      final board = ProgressBoard(
        hostNowMs: hostNow,
        receivedAtMs: deviceNow,
        agents: {
          'macro-1': const AgentProgress(
            agentId: 'macro-1',
            phase: ProgressPhase.working,
            headline: ProgressEstimate(
              isTask: true,
              threadId: 'th-cpi',
              taskId: 't-cpi',
              title: '整理 CPI 点评',
              phase: ProgressPhase.working,
              startedMs: hostNow - 300_000,
              stepsDone: 6,
              stepsExpected: 10,
              fraction: 0.62,
              etaMs: hostNow + 9 * 60 * 1000,
              etaLateMs: hostNow + 14 * 60 * 1000,
              samples: 8,
              basis: '按宏观研究员最近 8 个任务估算',
            ),
            tasks: [
              ProgressEstimate(
                isTask: true,
                threadId: 'th-cpi',
                taskId: 't-cpi',
                title: '整理 CPI 点评',
                phase: ProgressPhase.working,
                startedMs: hostNow - 300_000,
                stepsDone: 6,
                stepsExpected: 10,
                fraction: 0.62,
                etaMs: hostNow + 9 * 60 * 1000,
                etaLateMs: hostNow + 14 * 60 * 1000,
                samples: 8,
                basis: '按宏观研究员最近 8 个任务估算',
              ),
            ],
          ),
          // 模拟重连场景：agentsWorking 为空但主机 ProgressBoard 报告小维正在跑一轮非任务对话。
          'ops-1': const AgentProgress(
            agentId: 'ops-1',
            phase: ProgressPhase.working,
            headline: ProgressEstimate(
              isTask: false,
              threadId: 'th-ops-live',
              taskId: null,
              title: '这一轮',
              phase: ProgressPhase.working,
              startedMs: hostNow - 120_000,
              stepsDone: 3,
              stepsExpected: 5,
              fraction: 0.58,
              etaMs: hostNow + 3 * 60 * 1000,
              etaLateMs: null,
              samples: 5,
              basis: '按运维最近 5 轮估算',
            ),
            tasks: [],
          ),
        },
        attention: const [],
      );

      final snap = TaskProgressSnapshot.collect(
        bodies: bodies,
        roles: const [
          Role(id: 'macro', name: '宏观研究', description: ''),
          Role(id: 'ops', name: '运维测试', description: ''),
        ],
        tasks: tasks,
        agentsWorking: const {},
        schedules: const [],
        subAgents: const [],
        hostProgress: board,
        nowMs: deviceNow,
      );

      final taskItem = snap.activeRuns.firstWhere((r) => r.id == 'task:t-cpi');
      expect(taskItem.progress, closeTo(0.62, 0.01));
      expect(taskItem.stepIndex, 6);
      expect(taskItem.stepTotal, 10);
      expect(taskItem.etaMinutes, 9);
      expect(taskItem.stepSummary, '按宏观研究员最近 8 个任务估算');

      final turnItem = snap.activeRuns.firstWhere((r) => r.id == 'turn:ops-1');
      expect(turnItem.stage, TaskRunStage.running);
      expect(turnItem.progress, closeTo(0.58, 0.01));
      expect(turnItem.etaMinutes, 3);
      expect(turnItem.threadId, 'th-ops-live');
    });
  });
}
