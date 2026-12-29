// 并发任务进度与每日固定例行数据模型、ETA 估算与聚合器（2026-11-28 设计定稿：裸悬魂游细条 A + 下缘护盾例行轨）。
//
// 数据从哪来（m2-spec D-48）：
// - 任务：主机的 `Task`。进度、步数、预计剩余时间优先用主机 `list_progress` 的估算；受阻了多久按 `blocked_since_ms` 算
//   （旧主机没有时退回 `updated_at_ms`）。
// - 例行：主机的 `ScheduleView`。“均耗”是 `avg_duration_ms`（最近 20 次里成功、做完的那几次用时的中位数），还没有
//   这样的运行时不写；今天跑没跑、跑完用了多久看 `today_runs`（旧主机退回 `last_run`）。
// - 定时任务开的对话：`list_progress` 的估算带 `schedule_id`，这一轮画成金色的例行航迹，对应的例行标成执行中。
// - [TaskProgressSnapshot.collect] 把这些和演示模式的本地数据（`LocalTaskProgress`，local_task_progress.dart）合成一份快照，
//   顶部进度条、小组卷帘、天穹星球悬停的卡片共用。排序：活跃的按 `createdAtMs` 降序，最新的在最左。
// - 小组：岗位写了 `squad_name`（m2-spec D-60）就用它当小组名。小兵（带 `lead` 的员工）的任务和正在做的一轮，
//   主机进度表里本来就有一行，这里挂到组长名下（`agentId` 是组长、`subAgentId` 是小兵），进度用主机的估算。

import 'package:flutter/foundation.dart';

import '../../l10n/l10n.dart';
import '../../progress.dart';
import '../../protocol/models.dart';
import '../../star_map.dart';
import 'celestial_body.dart';
import 'stone_charm.dart';
import 'sub_agent.dart';

/// 任务性质：临时并发派发 vs 每日/周期固定例行。
enum TaskTrackKind {
  adhoc('临时派发'),
  routine('固定例行');

  const TaskTrackKind(this._label);
  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);
}

/// 并发任务执行阶段。
enum TaskRunStage {
  running('进行中'),
  blocked('受阻'),
  queued('待开始'),
  done('已完成');

  const TaskRunStage(this._label);
  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);

  bool get isActive => this == TaskRunStage.running || this == TaskRunStage.blocked || this == TaskRunStage.queued;
}

/// 每日固定例行项状态（对应下缘 3.5px 护盾细轨小格）。
enum RoutineStatus {
  done('已完成'),
  running('运行中'),
  upcoming('待触发'),
  failed('上次失败'),
  disabled('已停用');

  const RoutineStatus(this._label);
  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);
}

/// 数据来源标记（区分真实主机协议与前端演示/本地闭环）。
enum TaskProgressSource { backendTask, backendTurn, backendSchedule, localDemo }

/// 单条并发任务进度记录（顶部主条分段、展开面板左栏卡片、星球悬停浮卡共用）。
@immutable
class TaskProgressItem {
  const TaskProgressItem({
    required this.id,
    required this.title,
    required this.agentId,
    required this.agentName,
    required this.celestial,
    required this.kind,
    required this.stage,
    required this.progress,
    required this.stepIndex,
    required this.stepTotal,
    required this.stepSummary,
    required this.createdAtMs,
    required this.startedAtMs,
    required this.source,
    this.roleLabel = '',
    this.etaMinutes,
    this.blockedMinutes,
    this.dueMs,
    this.completedAtMs,
    this.durationMinutes,
    this.threadId,
    this.scheduleId,
    this.task,
    this.subAgentNotes = const [],
    this.subAgentId,
    this.subAgentCharm,
    this.subAgentTone = StoneCharmTone.stone,
    this.subAgentStatus = SubAgentStatus.running,
    this.subAgentEphemeral = false,
    this.actorSeed = 0.0,
  });

  final String id;
  final String title;
  final String agentId;
  final String agentName;
  final CelestialStyle celestial;
  final String roleLabel;
  final TaskTrackKind kind;
  final TaskRunStage stage;

  /// 0.0..1.0 归一化进度。
  final double progress;
  final int stepIndex;
  final int stepTotal;
  final String stepSummary;

  /// 预计还需多少分钟完成（受阻或已完成时可为 null）。
  final int? etaMinutes;

  /// 若处于受阻态，已卡住多少分钟。
  final int? blockedMinutes;
  final int? dueMs;
  final int createdAtMs;
  final int startedAtMs;
  final int? completedAtMs;
  final int? durationMinutes;
  final String? threadId;
  final String? scheduleId;
  final Task? task;
  final List<String> subAgentNotes;
  final TaskProgressSource source;

  /// 若该条进度由组长麾下执行小兵承担，则非空并携带其真实石雕形态，顶栏直接渲染微缩 [StoneCharm]。
  final String? subAgentId;
  final StoneCharmStyle? subAgentCharm;
  final StoneCharmTone subAgentTone;
  final SubAgentStatus subAgentStatus;
  final bool subAgentEphemeral;

  /// 与天穹本体一致的稳定相位种子（确保顶栏微缩行星与下方公转星球纹理一致）。
  final double actorSeed;

  bool get isSubAgent => subAgentCharm != null;
  bool get isBlocked => stage == TaskRunStage.blocked;
  bool get isRoutine => kind == TaskTrackKind.routine;
  int get progressPercent => (progress.clamp(0.0, 1.0) * 100).round();

  TaskProgressItem copyWith({
    String? title,
    String? agentId,
    String? agentName,
    CelestialStyle? celestial,
    String? roleLabel,
    TaskTrackKind? kind,
    TaskRunStage? stage,
    double? progress,
    int? stepIndex,
    int? stepTotal,
    String? stepSummary,
    int? etaMinutes,
    bool clearEta = false,
    int? blockedMinutes,
    bool clearBlocked = false,
    int? dueMs,
    int? createdAtMs,
    int? startedAtMs,
    int? completedAtMs,
    int? durationMinutes,
    String? threadId,
    String? scheduleId,
    List<String>? subAgentNotes,
    double? actorSeed,
  }) => TaskProgressItem(
    id: id,
    title: title ?? this.title,
    agentId: agentId ?? this.agentId,
    agentName: agentName ?? this.agentName,
    celestial: celestial ?? this.celestial,
    roleLabel: roleLabel ?? this.roleLabel,
    kind: kind ?? this.kind,
    stage: stage ?? this.stage,
    progress: progress ?? this.progress,
    stepIndex: stepIndex ?? this.stepIndex,
    stepTotal: stepTotal ?? this.stepTotal,
    stepSummary: stepSummary ?? this.stepSummary,
    etaMinutes: clearEta ? null : (etaMinutes ?? this.etaMinutes),
    blockedMinutes: clearBlocked ? null : (blockedMinutes ?? this.blockedMinutes),
    dueMs: dueMs ?? this.dueMs,
    createdAtMs: createdAtMs ?? this.createdAtMs,
    startedAtMs: startedAtMs ?? this.startedAtMs,
    completedAtMs: completedAtMs ?? this.completedAtMs,
    durationMinutes: durationMinutes ?? this.durationMinutes,
    threadId: threadId ?? this.threadId,
    scheduleId: scheduleId ?? this.scheduleId,
    task: task,
    subAgentNotes: subAgentNotes ?? this.subAgentNotes,
    subAgentId: subAgentId,
    subAgentCharm: subAgentCharm,
    subAgentTone: subAgentTone,
    subAgentStatus: subAgentStatus,
    subAgentEphemeral: subAgentEphemeral,
    actorSeed: actorSeed ?? this.actorSeed,
    source: source,
  );

  /// 预留给未来后端同步的 Wire 载荷。
  Map<String, Object?> toPlannedWireJson() => {
    'id': id,
    'title': title,
    'agent_id': agentId,
    'kind': kind.name,
    'stage': stage.name,
    'progress': progress,
    'step_index': stepIndex,
    'step_total': stepTotal,
    'step_summary': stepSummary,
    if (etaMinutes != null) 'estimated_remaining_ms': etaMinutes! * 60 * 1000,
    if (dueMs != null) 'due_ms': dueMs,
    if (scheduleId != null) 'schedule_id': scheduleId,
    'started_at_ms': startedAtMs,
    'created_at_ms': createdAtMs,
  };
}

/// 单条每日/周期固定例行记录（顶部下缘 3.5px 护盾细轨 + 展开面板右栏清单共用）。
@immutable
class DailyRoutineItem {
  const DailyRoutineItem({
    required this.id,
    required this.title,
    required this.cron,
    required this.timeLabel,
    required this.sortMinutesOfDay,
    required this.agentName,
    required this.celestial,
    required this.status,
    this.avgMinutes,
    required this.detail,
    required this.enabled,
    required this.source,
    this.agentId,
    this.roleId,
    this.lastDurationMinutes,
    this.nextRunMs,
    this.lastThreadId,
    this.schedule,
    this.actorSeed = 0.0,
  });

  final String id;
  final String title;
  final String cron;

  /// 展示用的例行时刻（如 `08:00`、`14:20`、`23:00`）。
  final String timeLabel;

  /// 一天内分钟数（0..1439），用于例行槽稳定按日内先后排序。
  final int sortMinutesOfDay;
  final String? agentId;
  final String? roleId;
  final String agentName;
  final CelestialStyle celestial;
  final double actorSeed;
  final RoutineStatus status;

  /// 平时一次用多少分钟（主机的用时中位数）；还没有做完过的运行时为空，界面上不写。
  final int? avgMinutes;
  final int? lastDurationMinutes;
  final int? nextRunMs;
  final String? lastThreadId;
  final String detail;
  final bool enabled;
  final Schedule? schedule;
  final TaskProgressSource source;

  DailyRoutineItem copyWith({
    String? title,
    String? cron,
    String? timeLabel,
    int? sortMinutesOfDay,
    String? agentId,
    String? agentName,
    CelestialStyle? celestial,
    RoutineStatus? status,
    int? avgMinutes,
    int? lastDurationMinutes,
    int? nextRunMs,
    String? lastThreadId,
    String? detail,
    bool? enabled,
    double? actorSeed,
  }) => DailyRoutineItem(
    id: id,
    title: title ?? this.title,
    cron: cron ?? this.cron,
    timeLabel: timeLabel ?? this.timeLabel,
    sortMinutesOfDay: sortMinutesOfDay ?? this.sortMinutesOfDay,
    agentId: agentId ?? this.agentId,
    roleId: roleId,
    agentName: agentName ?? this.agentName,
    celestial: celestial ?? this.celestial,
    status: status ?? this.status,
    avgMinutes: avgMinutes ?? this.avgMinutes,
    lastDurationMinutes: lastDurationMinutes ?? this.lastDurationMinutes,
    nextRunMs: nextRunMs ?? this.nextRunMs,
    lastThreadId: lastThreadId ?? this.lastThreadId,
    detail: detail ?? this.detail,
    enabled: enabled ?? this.enabled,
    schedule: schedule,
    actorSeed: actorSeed ?? this.actorSeed,
    source: source,
  );

  Map<String, Object?> toPlannedWireJson() => {
    'id': id,
    'description': title,
    'cron': cron,
    if (agentId != null) 'agent_id': agentId,
    if (roleId != null) 'role_id': roleId,
    if (avgMinutes != null) 'avg_duration_ms': avgMinutes! * 60 * 1000,
    'enabled': enabled,
  };
}

/// 面板内 `+ 派发任务` / `+ 加例行` 的表单草稿。
@immutable
class CreateTaskProgressDraft {
  const CreateTaskProgressDraft({
    required this.kind,
    required this.title,
    required this.agentId,
    required this.estimatedMinutes,
    this.stepSummary = '',
    this.timeOfDay = '17:00',
    this.dueMs,
  });

  final TaskTrackKind kind;
  final String title;
  final String agentId;
  final int estimatedMinutes;
  final String stepSummary;

  /// 当 `kind == TaskTrackKind.routine` 时的固定触发时刻（`HH:mm`）。
  final String timeOfDay;
  final int? dueMs;
}

/// 本地演示池的同步端口；默认空实现，不向主机发请求。主机上的任务和例行由任务页、定时任务页直接改。
abstract interface class TaskProgressSyncPort {
  Future<void> syncDispatched(TaskProgressItem item);
  Future<void> syncUpdated(TaskProgressItem item);
  Future<void> syncRoutineSaved(DailyRoutineItem routine);
  Future<void> syncRoutineTriggered(DailyRoutineItem routine);
}

class NoopTaskProgressSyncPort implements TaskProgressSyncPort {
  const NoopTaskProgressSyncPort();

  @override
  Future<void> syncDispatched(TaskProgressItem item) async {}

  @override
  Future<void> syncUpdated(TaskProgressItem item) async {}

  @override
  Future<void> syncRoutineSaved(DailyRoutineItem routine) async {}

  @override
  Future<void> syncRoutineTriggered(DailyRoutineItem routine) async {}
}

/// 单个“组长行星 + 麾下执行小兵”小组的实时执行视图（用于顶部进度条点击展开的小组看板）。
@immutable
class TaskSquadGroup {
  const TaskSquadGroup({
    required this.leadAgentId,
    required this.leadName,
    required this.roleLabel,
    required this.celestial,
    required this.actorSeed,
    required this.leadRuns,
    required this.subAgentRuns,
    required this.idleSubAgents,
    this.squadName,
  });

  final String leadAgentId;
  final String leadName;
  final String roleLabel;
  final CelestialStyle celestial;
  final double actorSeed;

  /// 组长直接负责的活跃任务。
  final List<TaskProgressItem> leadRuns;

  /// 该组麾下正在执行或受阻的石雕小兵任务。
  final List<TaskProgressItem> subAgentRuns;

  /// 该组麾下当前待命的小兵数量。
  final int idleSubAgents;

  bool get hasActiveWork => leadRuns.isNotEmpty || subAgentRuns.isNotEmpty;
  bool get hasBlocked => leadRuns.any((r) => r.isBlocked) || subAgentRuns.any((r) => r.isBlocked);
  int get blockedCount => leadRuns.where((r) => r.isBlocked).length + subAgentRuns.where((r) => r.isBlocked).length;
  int get activeCount => leadRuns.length + subAgentRuns.length;

  int get newestCreatedAtMs {
    var best = 0;
    for (final r in [...leadRuns, ...subAgentRuns]) {
      if (r.createdAtMs > best) best = r.createdAtMs;
    }
    return best;
  }

  /// 本小组所有未受阻任务里最长的预计剩余分钟数（面板只标剩余时间）。
  int? get maxRemainingMinutes {
    int? best;
    for (final r in [...leadRuns, ...subAgentRuns]) {
      final m = r.etaMinutes;
      if (m == null || r.isBlocked) continue;
      if (best == null || m > best) best = m;
    }
    return best;
  }

  /// 本小组最长的受阻卡顿分钟数。
  int? get maxBlockedMinutes {
    int? best;
    for (final r in [...leadRuns, ...subAgentRuns]) {
      final m = r.blockedMinutes;
      if (m == null) continue;
      if (best == null || m > best) best = m;
    }
    return best;
  }

  /// 本小组主进度（供左侧组长行星精密进度环展示：优先主任务进度，无主任务时取小兵均值）。
  double get leadProgress {
    if (leadRuns.isNotEmpty) return leadRuns.first.progress.clamp(0.0, 1.0);
    if (subAgentRuns.isNotEmpty) {
      final sum = subAgentRuns.fold<double>(0.0, (acc, r) => acc + r.progress);
      return (sum / subAgentRuns.length).clamp(0.0, 1.0);
    }
    return 0.0;
  }

  /// 岗位写了的小组正式名称（`squad_name`，m2-spec D-60）；没写时为空。
  final String? squadName;

  /// 小组展示名：岗位写了 `squad_name` 就用它；否则用岗位名加“组”（如 `内容组`），没有明确岗位名时退回组长名。
  String get squadDisplayName {
    final official = squadName?.trim();
    if (official != null && official.isNotEmpty) return official;
    final raw = roleLabel.trim();
    if (raw.isEmpty || raw == tr('演示小组') || raw == tr('演示星球')) return leadName;
    return raw.endsWith(tr('组')) ? raw : tr('{raw}组', {'raw': raw});
  }

  /// 本小组主任务是否为例行任务。
  bool get isPrimaryRoutine => leadRuns.isNotEmpty && leadRuns.first.isRoutine;
}

/// 暂停属于员工。暂停会取消当前轮次，即使已经没有任务也要保留此人。
typedef PausedActor = ({String id, String name, String? leadId, List<TaskProgressItem> runs});

/// 顶部进度条、展开双栏面板、天穹星球悬停卡三处共用的统一只读快照。
@immutable
class TaskProgressSnapshot {
  const TaskProgressSnapshot({
    required this.activeRuns,
    this.paused = const {},
    required this.completedToday,
    required this.routines,
    required this.nowMs,
  });

  /// 此刻所有活跃并发任务，按 `createdAtMs` 降序排列（最新任务永远在最左侧头位 index 0）。
  final List<TaskProgressItem> activeRuns;
  final Map<String, PausedActor> paused;

  /// 今日已完成的任务复盘（按完成时间倒序）。
  final List<TaskProgressItem> completedToday;

  /// 今日全部固定例行项（按日内时刻升序排列）。
  final List<DailyRoutineItem> routines;

  final int nowMs;

  int get runningCount => activeRuns.where((r) => r.stage == TaskRunStage.running).length;
  int get blockedCount => activeRuns.where((r) => r.stage == TaskRunStage.blocked).length;
  int get doneRoutineCount => routines.where((r) => r.status == RoutineStatus.done).length;
  int get enabledRoutineCount => routines.where((r) => r.enabled).length;

  /// 全部活跃并发任务中最大的预计剩余分钟数（“全完大致还需多久”）。
  int? get maxRemainingMinutes {
    int? best;
    for (final r in activeRuns) {
      final m = r.etaMinutes;
      if (m == null || r.isBlocked) continue;
      if (best == null || m > best) best = m;
    }
    return best;
  }

  /// 最早将完成的预计剩余分钟数。
  int? get soonestRemainingMinutes {
    int? best;
    for (final r in activeRuns) {
      final m = r.etaMinutes;
      if (m == null || r.isBlocked) continue;
      if (best == null || m < best) best = m;
    }
    return best;
  }

  /// 顶部细轨最右侧的客观实时状态英文标注（不猜测 AI 耗时：如 `6 running`、`5 active · 1 blocked`、`2 blocked`、`next 23:00`、`all clear`）。
  String get topSummaryEta {
    if (paused.isEmpty) return _activeSummary;
    final label = '${paused.length} paused';
    return activeRuns.isEmpty ? label : '$_activeSummary · $label';
  }

  String get _activeSummary {
    if (activeRuns.isEmpty) {
      final next = nextUpcomingRoutine;
      if (next != null) return 'next ${next.timeLabel}';
      return 'all clear';
    }
    final blocked = blockedCount;
    final nonBlocked = activeRuns.length - blocked;
    if (blocked > 0 && nonBlocked > 0) return '$nonBlocked active · $blocked blocked';
    if (blocked > 0) return '$blocked blocked';
    return '$nonBlocked running';
  }

  /// 下一班待触发的固定例行项。
  DailyRoutineItem? get nextUpcomingRoutine {
    for (final r in routines) {
      if (r.status == RoutineStatus.upcoming && r.enabled) return r;
    }
    return null;
  }

  /// 某颗星球当前手上的全部活跃并发任务（用于天穹星球悬停多任务 ETA 卡）。
  List<TaskProgressItem> activeForAgent(String agentId) => [
    for (final r in activeRuns)
      if (r.agentId == agentId) r,
  ];

  /// 某颗星球负责的固定例行列表。
  List<DailyRoutineItem> routinesForAgent(String agentId, {String? roleId}) => [
    for (final r in routines)
      if (r.agentId == agentId || (r.agentId == null && roleId != null && r.roleId == roleId)) r,
  ];

  /// 某颗星球下一班待触发的例行任务。
  DailyRoutineItem? nextRoutineForAgent(String agentId, {String? roleId}) {
    for (final r in routinesForAgent(agentId, roleId: roleId)) {
      if (r.status == RoutineStatus.upcoming && r.enabled) return r;
    }
    return null;
  }

  /// 按“每颗组长行星 = 一个小组”归组，供点击顶部进度条展开的「小组执行进度」面板使用。
  /// 返回：有活跃任务或活跃小兵的 [active] 小组（按最新任务优先排序）与其余 [standby] 待命小组。
  ({List<TaskSquadGroup> active, List<TaskSquadGroup> standby}) squadGroups({
    required List<BotBody> leadBodies,
    required List<Role> roles,
    required List<SubAgentRecord> subAgents,
    String? chiefAgentId,
  }) {
    final roleNames = {for (final r in roles) r.id: r.name};
    final squadNames = {for (final r in roles) r.id: r.squadName};
    String roleLabelOf(BotBody b, List<TaskProgressItem> runs) {
      if (b.agent.role != 'demo') return roleNames[b.agent.role] ?? b.agent.role;
      for (final r in runs) {
        final lbl = r.roleLabel.trim();
        if (lbl.isNotEmpty && lbl != tr('演示星球') && lbl != tr('演示小组')) return lbl;
      }
      return tr('演示小组');
    }

    double seedFor(String key) => ((key.hashCode & 0x7fffffff) % 997) / 997.0;

    final bodyById = {for (final b in leadBodies) b.agent.id: b};
    final leadRunsByAgent = <String, List<TaskProgressItem>>{};
    final subRunsByAgent = <String, List<TaskProgressItem>>{};
    final coveredSubIds = <String>{};

    for (final item in activeRuns) {
      if (item.isSubAgent) {
        (subRunsByAgent[item.agentId] ??= []).add(item);
        if (item.subAgentId != null) coveredSubIds.add(item.subAgentId!);
      } else {
        (leadRunsByAgent[item.agentId] ??= []).add(item);
      }
    }

    final idleSubCountByAgent = <String, int>{};
    for (final s in subAgents) {
      if (!coveredSubIds.contains(s.id) && !paused.containsKey(s.id)) {
        idleSubCountByAgent[s.parentAgentId] = (idleSubCountByAgent[s.parentAgentId] ?? 0) + 1;
      }
    }

    final seenLeadIds = <String>{};
    final activeGroups = <TaskSquadGroup>[];
    final standbyGroups = <TaskSquadGroup>[];

    for (final body in leadBodies) {
      final id = body.agent.id;
      seenLeadIds.add(id);
      final leadRuns = leadRunsByAgent[id] ?? const <TaskProgressItem>[];
      final subRuns = subRunsByAgent[id] ?? const <TaskProgressItem>[];
      if (leadRuns.isEmpty && subRuns.isEmpty) {
        if (id == chiefAgentId || paused.containsKey(id)) continue;
        standbyGroups.add(
          TaskSquadGroup(
            leadAgentId: id,
            leadName: body.agent.name,
            roleLabel: roleLabelOf(body, const []),
            squadName: squadNames[body.agent.role],
            celestial: CelestialStyle.fromCelestial(body.celestial),
            actorSeed: seedFor(id),
            leadRuns: const [],
            subAgentRuns: const [],
            idleSubAgents: idleSubCountByAgent[id] ?? 0,
          ),
        );
      } else {
        activeGroups.add(
          TaskSquadGroup(
            leadAgentId: id,
            leadName: body.agent.name,
            roleLabel: roleLabelOf(body, leadRuns),
            squadName: squadNames[body.agent.role],
            celestial: CelestialStyle.fromCelestial(body.celestial),
            actorSeed: seedFor(id),
            leadRuns: leadRuns,
            subAgentRuns: subRuns,
            idleSubAgents: idleSubCountByAgent[id] ?? 0,
          ),
        );
      }
    }

    // 兜底：若存在归属未知 agentId 的活跃任务，也单独建组展示，绝不漏掉。
    final orphanIds = {...leadRunsByAgent.keys, ...subRunsByAgent.keys}.where((id) => !seenLeadIds.contains(id));
    for (final id in orphanIds) {
      final leadRuns = leadRunsByAgent[id] ?? const <TaskProgressItem>[];
      final subRuns = subRunsByAgent[id] ?? const <TaskProgressItem>[];
      final sample = leadRuns.isNotEmpty ? leadRuns.first : subRuns.first;
      final body = bodyById[id];
      activeGroups.add(
        TaskSquadGroup(
          leadAgentId: id,
          leadName: body?.agent.name ?? (sample.isSubAgent ? id : sample.agentName),
          roleLabel: body != null ? roleLabelOf(body, leadRuns) : sample.roleLabel,
          squadName: body != null ? squadNames[body.agent.role] : null,
          celestial: sample.celestial,
          actorSeed: seedFor(id),
          leadRuns: leadRuns,
          subAgentRuns: subRuns,
          idleSubAgents: idleSubCountByAgent[id] ?? 0,
        ),
      );
    }

    activeGroups.sort((a, b) {
      final t = b.newestCreatedAtMs.compareTo(a.newestCreatedAtMs);
      return t != 0 ? t : a.leadAgentId.compareTo(b.leadAgentId);
    });

    return (active: activeGroups, standby: standbyGroups);
  }

  /// 汇总真实后端数据（含主机 `list_progress` 的 [ProgressBoard]）+ 前端演示/本地数据，生成统一快照。
  static TaskProgressSnapshot collect({
    required List<BotBody> bodies,
    required List<Role> roles,
    required List<Task> tasks,
    required Set<String> agentsWorking,
    required List<Schedule> schedules,
    required List<SubAgentRecord> subAgents,
    Set<String> pausedAgentIds = const {},
    ProgressBoard? hostProgress,
    List<TaskProgressItem> localRuns = const [],
    List<DailyRoutineItem> localRoutines = const [],
    int? nowMs,
  }) {
    final now = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    final dayStart = _startOfLocalDayMs(now);
    final bodyById = {for (final b in bodies) b.agent.id: b};
    final roleById = {for (final r in roles) r.id: r};
    final scheduleById = {for (final s in schedules) s.id: s};
    final subById = {for (final s in subAgents) s.id: s};

    // 主机进度表按 taskId 建立索引，供真实任务直接消费服务端历史推算出的进度、步数与 ETA。
    final hostTaskEstimates = <String, ProgressEstimate>{};
    if (hostProgress != null) {
      for (final ap in hostProgress.agents.values) {
        for (final est in ap.tasks) {
          final tid = est.taskId;
          if (tid != null && tid.isNotEmpty) {
            hostTaskEstimates[tid] = est;
          }
        }
      }
    }

    CelestialStyle styleFor(String? agentId) {
      if (agentId == null) return CelestialStyle.star;
      final b = bodyById[agentId];
      if (b != null) return CelestialStyle.fromCelestial(b.celestial);
      return CelestialStyle.oceanic;
    }

    double seedFor(String? id) {
      if (id == null || id.isEmpty) return 0.0;
      return ((id.hashCode & 0x7fffffff) % 997) / 997.0;
    }

    // 小兵的进度项挂到组长名下（D-60）：agentId 换成组长，带上小兵的形态。
    TaskProgressItem asSubAgentRun(TaskProgressItem r, SubAgentRecord s) {
      final leadName = bodyById[s.parentAgentId]?.agent.name;
      return TaskProgressItem(
        id: r.id,
        title: r.title,
        agentId: s.parentAgentId,
        agentName: s.name,
        celestial: styleFor(s.parentAgentId),
        roleLabel: leadName != null ? tr('{leadName} 麾下小兵', {'leadName': leadName}) : tr('执行小兵'),
        kind: r.kind,
        stage: r.stage,
        progress: r.progress,
        stepIndex: r.stepIndex,
        stepTotal: r.stepTotal,
        stepSummary: r.stepSummary,
        etaMinutes: r.etaMinutes,
        blockedMinutes: r.blockedMinutes,
        dueMs: r.dueMs,
        createdAtMs: r.createdAtMs,
        startedAtMs: r.startedAtMs,
        completedAtMs: r.completedAtMs,
        durationMinutes: r.durationMinutes,
        threadId: r.threadId,
        scheduleId: r.scheduleId,
        task: r.task,
        subAgentId: s.id,
        subAgentCharm: s.charm,
        subAgentTone: s.tone,
        subAgentStatus: s.status,
        subAgentEphemeral: s.lifecycle == SubAgentLifecycle.ephemeral,
        actorSeed: seedFor(s.id),
        source: r.source,
      );
    }

    String nameFor(String? agentId, String? roleId) {
      if (agentId != null && bodyById[agentId] != null) return bodyById[agentId]!.agent.name;
      if (roleId != null && roleById[roleId] != null) return roleById[roleId]!.name ?? roleId;
      return agentId ?? roleId ?? tr('待认领');
    }

    String roleLabelFor(String? agentId, String? roleId) {
      final rid = roleId ?? bodyById[agentId]?.agent.role;
      if (rid == null || rid == 'demo') return tr('数字员工');
      return roleById[rid]?.name ?? rid;
    }

    // 预统计同 originThreadId 下的子任务完成度，用于推导复合任务进度。
    final childrenByOrigin = <String, List<Task>>{};
    for (final t in tasks) {
      final o = t.originThreadId;
      if (o != null && o.isNotEmpty) {
        (childrenByOrigin[o] ??= []).add(t);
      }
    }

    final active = <TaskProgressItem>[];
    final completed = <TaskProgressItem>[];
    final coveredAgents = <String>{};
    final seenRunIds = <String>{};

    // 1. 真实主机 Task（排除 pending_approval——它们已停泊到左下审批槽）。
    for (final t in tasks) {
      if (t.status == 'cancelled' || t.isPendingApproval) continue;
      final aid = t.assignee ?? '';
      if (t.status == 'done') {
        if (t.updatedAtMs >= dayStart) {
          final dur = ((t.updatedAtMs - t.createdAtMs) / 60000).round().clamp(1, 999);
          final doneSub = subById[aid];
          final doneItem = (TaskProgressItem(
            id: 'task:${t.id}',
            title: t.title,
            agentId: aid,
            agentName: nameFor(t.assignee, t.role),
            celestial: styleFor(t.assignee),
            roleLabel: roleLabelFor(t.assignee, t.role),
            kind: TaskTrackKind.adhoc,
            stage: TaskRunStage.done,
            progress: 1.0,
            stepIndex: 4,
            stepTotal: 4,
            stepSummary: (t.result ?? '').trim().isNotEmpty ? t.result!.trim() : tr('已完成交付'),
            createdAtMs: t.createdAtMs,
            startedAtMs: t.createdAtMs,
            completedAtMs: t.updatedAtMs,
            durationMinutes: dur,
            dueMs: t.dueMs,
            threadId: t.threadId ?? t.originThreadId,
            task: t,
            source: TaskProgressSource.backendTask,
          ));
          completed.add(doneSub != null ? asSubAgentRun(doneItem, doneSub) : doneItem);
        }
        continue;
      }

      if (!seenRunIds.add('task:${t.id}')) continue;
      if (aid.isNotEmpty) coveredAgents.add(aid);

      final isBlocked = t.status == 'blocked';
      final isWorking = aid.isNotEmpty && agentsWorking.contains(aid);
      final stage = isBlocked
          ? TaskRunStage.blocked
          : (t.status == 'in_progress' || isWorking)
          ? TaskRunStage.running
          : TaskRunStage.queued;

      final hostEst = hostTaskEstimates[t.id];
      final hostFraction = (hostEst != null && hostProgress != null) ? fractionAt(hostEst, hostProgress, now) : null;

      // 优先采用主机 `list_progress` 推算出的真实进度/步数/ETA；旧主机或无样本时退回同源子任务/小兵/时长兜底。
      final subs = [
        for (final s in subAgents)
          if (aid.isNotEmpty && s.parentAgentId == aid) s,
      ];
      final childTasks = t.threadId != null ? (childrenByOrigin[t.threadId!] ?? const <Task>[]) : const <Task>[];
      final double progress;
      final int stepTotal;
      final int stepIndex;
      final String stepSummary;
      if (hostEst != null && hostFraction != null) {
        progress = hostFraction.clamp(0.06, 0.98);
        stepTotal = (hostEst.stepsExpected ?? (hostEst.stepsDone + 1)).clamp(1, 999);
        stepIndex = hostEst.stepsDone.clamp(1, stepTotal);
        stepSummary = isBlocked
            ? (t.result?.trim().isNotEmpty == true ? t.result!.trim() : tr('任务受阻，等待人工介入'))
            : hostEst.basis.trim().isNotEmpty
            ? hostEst.basis.trim()
            : tr('第 {stepIndex}/{stepTotal} 步 · 主机推进中', {'stepIndex': stepIndex, 'stepTotal': stepTotal});
      } else if (childTasks.isNotEmpty) {
        final doneChildren = childTasks.where((c) => c.status == 'done').length;
        stepTotal = childTasks.length;
        stepIndex = (doneChildren + (stage == TaskRunStage.running ? 1 : 0)).clamp(1, stepTotal);
        progress = ((doneChildren + (stage == TaskRunStage.running ? 0.45 : 0.0)) / stepTotal).clamp(0.12, 0.94);
        stepSummary = isBlocked
            ? (t.result?.trim().isNotEmpty == true ? t.result!.trim() : tr('等待解除阻塞'))
            : tr('已收齐 {doneChildren}/{stepTotal} 项子任务', {'doneChildren': doneChildren, 'stepTotal': stepTotal});
      } else if (subs.isNotEmpty) {
        final doneSubs = subs.where((s) => s.status == SubAgentStatus.done).length;
        stepTotal = subs.length + 1;
        stepIndex = (doneSubs + 1).clamp(1, stepTotal);
        progress = ((doneSubs + (stage == TaskRunStage.running ? 0.55 : 0.15)) / stepTotal).clamp(0.16, 0.92);
        stepSummary = isBlocked
            ? (t.result?.trim().isNotEmpty == true ? t.result!.trim() : tr('执行受阻，等待确认'))
            : tr('第 {stepIndex}/{stepTotal} 步 · {currentAction}', {
                'stepIndex': stepIndex,
                'stepTotal': stepTotal,
                'currentAction': subs.first.currentAction,
              });
      } else {
        stepTotal = 4;
        if (stage == TaskRunStage.queued) {
          stepIndex = 1;
          progress = 0.14;
          stepSummary = tr('已排入执行，等待员工接手');
        } else if (isBlocked) {
          stepIndex = 2;
          progress = 0.40;
          stepSummary = t.result?.trim().isNotEmpty == true ? t.result!.trim() : tr('任务受阻，等待人工介入');
        } else {
          final elapsedMin = ((now - t.updatedAtMs) / 60000).clamp(0.0, 60.0);
          progress = (0.28 + (elapsedMin / 25.0) * 0.58).clamp(0.28, 0.88);
          stepIndex = (progress * stepTotal).ceil().clamp(1, stepTotal);
          stepSummary = isWorking
              ? tr('第 {stepIndex}/{stepTotal} 步 · 模型与工具执行中', {'stepIndex': stepIndex, 'stepTotal': stepTotal})
              : tr('第 {stepIndex}/{stepTotal} 步 · 持续推进中', {'stepIndex': stepIndex, 'stepTotal': stepTotal});
        }
      }

      final int? etaMin;
      int? blockedMin;
      if (isBlocked) {
        etaMin = null;
        // 主机记的受阻起始时刻按主机的时钟，换成本机的再算；旧主机没有时只能用最后更新时间近似。
        final since = t.blockedSinceMs;
        final sinceDevice = since == null
            ? t.updatedAtMs
            : (hostProgress != null ? hostProgress.toDevice(since) : since);
        blockedMin = ((now - sinceDevice) / 60000).round().clamp(1, 9999);
      } else if (hostEst != null && hostProgress != null && hostEst.etaMs != null) {
        final leftMs = hostEst.etaMs! - hostProgress.hostTimeAt(now);
        etaMin = (leftMs / 60000).ceil().clamp(1, 9999);
      } else {
        final elapsedMin = ((now - t.createdAtMs) / 60000).round().clamp(1, 180);
        if (t.dueMs != null && t.dueMs! > now) {
          final untilDue = ((t.dueMs! - now) / 60000).round().clamp(1, 9999);
          final projected = ((1.0 - progress) * mathMax(8.0, elapsedMin / progress.clamp(0.2, 0.95))).round();
          etaMin = projected < untilDue ? projected.clamp(1, 240) : untilDue.clamp(1, 240);
        } else {
          etaMin = ((1.0 - progress) * 22.0).round().clamp(2, 60);
        }
      }

      final startedAt = (hostEst != null && hostProgress != null)
          ? hostProgress.toDevice(hostEst.startedMs)
          : t.createdAtMs;

      final taskSub = subById[aid];
      final taskItem = (TaskProgressItem(
        id: 'task:${t.id}',
        title: t.title,
        agentId: aid,
        agentName: nameFor(t.assignee, t.role),
        celestial: styleFor(t.assignee),
        roleLabel: roleLabelFor(t.assignee, t.role),
        kind: TaskTrackKind.adhoc,
        stage: stage,
        progress: progress,
        stepIndex: stepIndex,
        stepTotal: stepTotal,
        stepSummary: stepSummary,
        etaMinutes: etaMin,
        blockedMinutes: blockedMin,
        dueMs: t.dueMs,
        createdAtMs: t.createdAtMs,
        startedAtMs: startedAt,
        threadId: t.threadId ?? t.originThreadId,
        task: t,
        subAgentNotes: [
          for (final s in subs.take(3)) '${s.name} ${s.status == SubAgentStatus.done ? "✓" : s.status.label}',
        ],
        actorSeed: seedFor(t.assignee),
        source: TaskProgressSource.backendTask,
      ));
      active.add(taskSub != null ? asSubAgentRun(taskItem, taskSub) : taskItem);
    }

    // 2. 正在运行一轮但尚未建 Task 的员工（结合主机 `list_progress` 在途轮次 + `agentsWorking`，断线重连也不丢）。
    final liveTurnAgentIds = <String>{...agentsWorking};
    if (hostProgress != null) {
      for (final ap in hostProgress.agents.values) {
        final head = ap.headline;
        if (head != null && !head.isTask && head.phase != ProgressPhase.idle && head.phase != ProgressPhase.unknown) {
          liveTurnAgentIds.add(ap.agentId);
        }
      }
    }
    for (final aid in liveTurnAgentIds) {
      if (coveredAgents.contains(aid)) continue;
      // 小兵正在做的一轮：画在组长名下（D-60）。
      final turnSub = subById[aid];
      final b = bodyById[turnSub?.parentAgentId ?? aid];
      if (b == null) continue;
      final id = 'turn:$aid';
      if (!seenRunIds.add(id)) continue;
      final head = hostProgress?.of(aid)?.headline;
      final turnEst = (head != null && !head.isTask) ? head : null;
      final turnBlocked =
          turnEst != null && (turnEst.phase == ProgressPhase.blocked || turnEst.phase == ProgressPhase.failed);
      final turnQueued = turnEst != null && turnEst.phase == ProgressPhase.queued;
      final turnStage = turnBlocked
          ? TaskRunStage.blocked
          : turnQueued
          ? TaskRunStage.queued
          : TaskRunStage.running;
      final turnProgress = (turnEst != null && hostProgress != null)
          ? (fractionAt(turnEst, hostProgress, now)?.clamp(0.06, 0.98) ?? (turnQueued ? 0.14 : 0.48))
          : 0.48;
      final turnStepTotal = turnEst != null ? (turnEst.stepsExpected ?? (turnEst.stepsDone + 1)).clamp(1, 999) : 4;
      final turnStepIndex = turnEst != null ? turnEst.stepsDone.clamp(1, turnStepTotal) : 2;
      final turnEta = turnBlocked
          ? null
          : (turnEst != null && hostProgress != null && turnEst.etaMs != null)
          ? ((turnEst.etaMs! - hostProgress.hostTimeAt(now)) / 60000).ceil().clamp(1, 9999)
          : 4;
      final turnStarted = (turnEst != null && hostProgress != null)
          ? hostProgress.toDevice(turnEst.startedMs)
          : now - 90000;
      // 定时任务开的对话（m2-spec D-48）：画成例行，标题用定时任务的说明。
      final scheduleId = turnEst?.scheduleId;
      final schedule = scheduleId == null ? null : scheduleById[scheduleId];
      final turnTitle = (schedule != null && schedule.description.trim().isNotEmpty)
          ? schedule.description.trim()
          : (turnEst != null && turnEst.title.trim().isNotEmpty && turnEst.title != tr('这一轮'))
          ? turnEst.title.trim()
          : tr('正在处理对话请求');
      final turnItem = (TaskProgressItem(
        id: id,
        title: turnTitle,
        agentId: aid,
        agentName: b.agent.name,
        celestial: CelestialStyle.fromCelestial(b.celestial),
        roleLabel: scheduleId != null ? tr('每日固定例行') : roleLabelFor(aid, b.agent.role),
        kind: scheduleId != null ? TaskTrackKind.routine : TaskTrackKind.adhoc,
        stage: turnStage,
        progress: turnProgress,
        stepIndex: turnStepIndex,
        stepTotal: turnStepTotal,
        stepSummary: (turnEst != null && turnEst.basis.trim().isNotEmpty) ? turnEst.basis.trim() : tr('实时流式生成与工具调用中'),
        etaMinutes: turnEta,
        blockedMinutes: turnBlocked ? ((now - turnStarted) / 60000).round().clamp(1, 9999) : null,
        createdAtMs: turnStarted,
        startedAtMs: turnStarted,
        threadId: turnEst?.threadId ?? b.focusThreadId,
        scheduleId: scheduleId,
        actorSeed: seedFor(aid),
        source: TaskProgressSource.backendTurn,
      ));
      active.add(turnSub != null ? asSubAgentRun(turnItem, turnSub) : turnItem);
    }

    // 3. 合并前端本地闭环/演示任务（实时对齐当前星球形态、相位种子与名称）。
    for (final item in localRuns) {
      if (!seenRunIds.add(item.id)) continue;
      final synced = item.copyWith(
        agentName: item.isSubAgent ? item.agentName : (bodyById[item.agentId]?.agent.name ?? item.agentName),
        celestial: bodyById[item.agentId] != null ? styleFor(item.agentId) : item.celestial,
        actorSeed: seedFor(item.subAgentId ?? item.agentId),
      );
      if (synced.stage == TaskRunStage.done) {
        completed.add(synced);
      } else {
        active.add(synced);
      }
    }

    // 3.5 把正在执行中的真实执行小兵（石雕卫星）也微缩挂到顶栏，除非已有同 subAgentId 的进度项。
    final coveredSubIds = {
      for (final r in active)
        if (r.subAgentId != null) r.subAgentId!,
    };
    for (final s in subAgents) {
      if (s.status != SubAgentStatus.running && s.status != SubAgentStatus.failed) continue;
      if (coveredSubIds.contains(s.id)) continue;
      // 主机进度表里有这位小兵：以主机为准，他手上的活上面已经挂过了，没挂就是没在做。
      if (hostProgress?.of(s.id) != null) continue;
      final runId = 'sub:${s.id}';
      if (!seenRunIds.add(runId)) continue;
      final isErr = s.status == SubAgentStatus.failed;
      final stepCount = s.steps.length.clamp(1, 6);
      final totalSteps = (stepCount + 1).clamp(3, 6);
      final prog = isErr ? 0.42 : (stepCount / totalSteps).clamp(0.22, 0.88);
      final leadName = bodyById[s.parentAgentId]?.agent.name;
      active.add(
        TaskProgressItem(
          id: runId,
          title: s.currentAction.isNotEmpty ? s.currentAction : tr('{sName}执行子任务', {'sName': s.name}),
          agentId: s.parentAgentId,
          agentName: s.name,
          celestial: styleFor(s.parentAgentId),
          roleLabel: leadName != null ? tr('{leadName} 麾下小兵', {'leadName': leadName}) : tr('执行小兵'),
          kind: TaskTrackKind.adhoc,
          stage: isErr ? TaskRunStage.blocked : TaskRunStage.running,
          progress: prog,
          stepIndex: stepCount,
          stepTotal: totalSteps,
          stepSummary: s.steps.isNotEmpty ? s.steps.last.title : s.specialty,
          etaMinutes: isErr ? null : ((1.0 - prog) * 12).round().clamp(2, 20),
          blockedMinutes: isErr ? 5 : null,
          createdAtMs: s.steps.isNotEmpty ? s.steps.last.atMs : s.createdAtMs,
          startedAtMs: s.createdAtMs,
          subAgentId: s.id,
          subAgentCharm: s.charm,
          subAgentTone: s.tone,
          subAgentStatus: s.status,
          subAgentEphemeral: s.lifecycle == SubAgentLifecycle.ephemeral,
          actorSeed: seedFor(s.id),
          source: TaskProgressSource.localDemo,
        ),
      );
    }

    // 主机推暂停和刷新在途进度可能先后到达。按实际执行人分开，不能用
    // 组长的暂停覆盖还在工作的下属，也不能把暂停者算进运行数、待命数或 ETA。
    final paused = <String, PausedActor>{
      for (final b in bodies)
        if (b.paused || pausedAgentIds.contains(b.agent.id))
          b.agent.id: (id: b.agent.id, name: b.agent.name, leadId: null, runs: []),
      for (final s in subAgents)
        if (s.status == SubAgentStatus.paused || pausedAgentIds.contains(s.id))
          s.id: (id: s.id, name: s.name, leadId: s.parentAgentId, runs: []),
    };
    if (paused.isNotEmpty) {
      active.removeWhere((run) {
        final actor = paused[run.subAgentId ?? run.agentId];
        if (actor == null) return false;
        actor.runs.add(run);
        return true;
      });
    }

    // 排序：最新任务永远压在最左侧（createdAtMs 降序；同毫秒按 id 稳定排）。
    active.sort((a, b) {
      final t = b.createdAtMs.compareTo(a.createdAtMs);
      return t != 0 ? t : a.id.compareTo(b.id);
    });
    completed.sort((a, b) => (b.completedAtMs ?? b.createdAtMs).compareTo(a.completedAtMs ?? a.createdAtMs));

    // 4. 聚合每日固定例行（优先真实主机 Schedule，其次本地演示/自建例行）。
    final activeScheduleIds = {
      for (final r in active)
        if (r.scheduleId != null) r.scheduleId!,
    };
    final routines = <DailyRoutineItem>[];
    final seenRoutineIds = <String>{};

    for (final sc in schedules) {
      if (!seenRoutineIds.add(sc.id)) continue;
      final targetAgentId = sc.to?.agent ?? _firstAgentForRole(bodies, sc.to?.role);
      final parsed = parseCronDailyTime(sc.cron, fallbackMs: sc.nextRunMs);
      // 今天最近的一次运行：新主机给 `today_runs`（按这条定时任务的时区算“今天”，m2-spec D-48），
      // 旧主机只有上一次，按本机的今天判断。
      final todayRuns = sc.todayRuns;
      final LastRun? last = todayRuns != null
          ? (todayRuns.isEmpty ? null : todayRuns.first)
          : (sc.lastRun != null && sc.lastRun!.atMs >= dayStart ? sc.lastRun : null);
      final ranToday = last != null;
      final hostRunning = last?.running ?? false;
      final RoutineStatus status;
      if (!sc.enabled) {
        status = RoutineStatus.disabled;
      } else if (activeScheduleIds.contains(sc.id) ||
          hostRunning ||
          (todayRuns == null && targetAgentId != null && agentsWorking.contains(targetAgentId) && ranToday)) {
        status = RoutineStatus.running;
      } else if (ranToday) {
        status = last.ok ? RoutineStatus.done : RoutineStatus.failed;
      } else {
        status = RoutineStatus.upcoming;
      }
      final lastMinutes = _minutesOrNull(last?.durationMs);
      final detail = switch (status) {
        RoutineStatus.disabled => tr('已停用 · {cron}', {'cron': sc.cron}),
        RoutineStatus.running => tr('正在执行中 · {cron}', {'cron': sc.cron}),
        RoutineStatus.done => lastMinutes != null ? tr('今日已完成（用时 {dur}m）', {'dur': lastMinutes}) : tr('今日已完成'),
        RoutineStatus.failed => tr('今日执行失败：{detail}', {'detail': last?.detail ?? tr('未知原因')}),
        RoutineStatus.upcoming =>
          sc.nextRunMs != null ? tr('下次触发 {time}', {'time': formatClockHm(sc.nextRunMs!)}) : sc.cron,
      };
      routines.add(
        DailyRoutineItem(
          id: sc.id,
          title: sc.description.isNotEmpty ? sc.description : sc.id,
          cron: sc.cron,
          timeLabel: parsed.label,
          sortMinutesOfDay: parsed.minutesOfDay,
          agentId: targetAgentId,
          roleId: sc.to?.role,
          agentName: nameFor(targetAgentId, sc.to?.role),
          celestial: styleFor(targetAgentId),
          status: status,
          avgMinutes: _minutesOrNull(sc.avgDurationMs),
          lastDurationMinutes: status == RoutineStatus.done ? lastMinutes : null,
          nextRunMs: sc.nextRunMs,
          lastThreadId: last?.threadId,
          detail: detail,
          enabled: sc.enabled,
          schedule: sc,
          actorSeed: seedFor(targetAgentId ?? sc.id),
          source: TaskProgressSource.backendSchedule,
        ),
      );
    }

    for (final lr in localRoutines) {
      if (!seenRoutineIds.add(lr.id)) continue;
      final isRunning = activeScheduleIds.contains(lr.id);
      final effectiveStatus = !lr.enabled
          ? RoutineStatus.disabled
          : isRunning
          ? RoutineStatus.running
          : lr.status;
      routines.add(
        lr.copyWith(
          agentName: (lr.agentId != null && bodyById[lr.agentId!] != null)
              ? bodyById[lr.agentId!]!.agent.name
              : lr.agentName,
          celestial: (lr.agentId != null && bodyById[lr.agentId!] != null) ? styleFor(lr.agentId) : lr.celestial,
          actorSeed: seedFor(lr.agentId ?? lr.id),
          status: effectiveStatus,
        ),
      );
    }

    routines.sort((a, b) {
      final c = a.sortMinutesOfDay.compareTo(b.sortMinutesOfDay);
      return c != 0 ? c : a.id.compareTo(b.id);
    });

    return TaskProgressSnapshot(
      activeRuns: active,
      paused: paused,
      completedToday: completed,
      routines: routines,
      nowMs: now,
    );
  }
}

String? _firstAgentForRole(List<BotBody> bodies, String? roleId) {
  if (roleId == null) return null;
  for (final b in bodies) {
    if (b.agent.role == roleId) return b.agent.id;
  }
  return null;
}

double mathMax(double a, double b) => a > b ? a : b;

/// 毫秒换成分钟（四舍五入，至少 1 分钟）；没有时为空。
int? _minutesOrNull(int? ms) => ms == null ? null : (ms / 60000).round().clamp(1, 9999);

int _startOfLocalDayMs(int nowMs) {
  final dt = DateTime.fromMillisecondsSinceEpoch(nowMs);
  return DateTime(dt.year, dt.month, dt.day).millisecondsSinceEpoch;
}

/// 从 5 段 cron（如 `30 8 * * *`）中提取日内时刻与排序分钟数。
({String label, int minutesOfDay}) parseCronDailyTime(String cron, {int? fallbackMs}) {
  final parts = cron.trim().split(RegExp(r'\s+'));
  if (parts.length >= 2) {
    final min = int.tryParse(parts[0]);
    final hour = int.tryParse(parts[1]);
    if (min != null && hour != null && min >= 0 && min < 60 && hour >= 0 && hour < 24) {
      final hh = hour.toString().padLeft(2, '0');
      final mm = min.toString().padLeft(2, '0');
      return (label: '$hh:$mm', minutesOfDay: hour * 60 + min);
    }
  }
  if (fallbackMs != null) {
    final dt = DateTime.fromMillisecondsSinceEpoch(fallbackMs);
    final hh = dt.hour.toString().padLeft(2, '0');
    final mm = dt.minute.toString().padLeft(2, '0');
    return (label: '$hh:$mm', minutesOfDay: dt.hour * 60 + dt.minute);
  }
  return (label: tr('定时'), minutesOfDay: 1439);
}

/// 解析 `HH:mm` 字符串成一天内分钟数。
int parseTimeOfDayMinutes(String hhmm) {
  final parts = hhmm.trim().split(':');
  if (parts.length == 2) {
    final h = int.tryParse(parts[0]);
    final m = int.tryParse(parts[1]);
    if (h != null && m != null && h >= 0 && h < 24 && m >= 0 && m < 60) {
      return h * 60 + m;
    }
  }
  return 17 * 60;
}

/// 短 ETA 格式（如 `~14m`、`~1h20m`）。
String formatEtaShort(int minutes) {
  final m = minutes.clamp(1, 9999);
  if (m < 60) return '~${m}m';
  final h = m ~/ 60;
  final rem = m % 60;
  return rem == 0 ? '~${h}h' : '~${h}h${rem}m';
}

/// 顶栏极轻英文 ETA 格式（如 `<1 min left`、`~14 min left`、`~1h 20m left`）。
String formatEtaEnglish(int minutes) {
  if (minutes <= 1) return '<1 min left';
  final m = minutes.clamp(1, 9999);
  if (m < 60) return '~$m min left';
  final h = m ~/ 60;
  final rem = m % 60;
  return rem == 0 ? '~${h}h left' : '~${h}h ${rem}m left';
}

/// 小组面板内纯剩余时间格式（如 `<1 min`、`~14 min`、`~1h 20m`，不附钟点时刻）。
String formatEtaRemaining(int minutes) {
  if (minutes <= 1) return '<1 min';
  final m = minutes.clamp(1, 9999);
  if (m < 60) return '~$m min';
  final h = m ~/ 60;
  final rem = m % 60;
  return rem == 0 ? '~${h}h' : '~${h}h ${rem}m';
}

/// 完整中文 ETA 描述（如 `还剩 ~14 分钟`、`还剩 ~1 小时 20 分`）。
String formatEtaLong(int minutes) {
  final m = minutes.clamp(1, 9999);
  if (m < 60) return tr('还剩 ~{m} 分钟', {'m': m});
  final h = m ~/ 60;
  final rem = m % 60;
  return rem == 0 ? tr('还剩 ~{h} 小时', {'h': h}) : tr('还剩 ~{h} 小时 {rem} 分', {'h': h, 'rem': rem});
}

/// 本地 `HH:mm` 时刻。
String formatClockHm(int ms) {
  final dt = DateTime.fromMillisecondsSinceEpoch(ms);
  return '${dt.hour.toString().padLeft(2, '0')}:${dt.minute.toString().padLeft(2, '0')}';
}
