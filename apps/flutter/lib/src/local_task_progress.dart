// 演示模式和测试用的本地任务进度池：并发任务和每日固定例行（issue #111 第 10 条，从 app_state.dart 拆出来）。
//
// 连上主机时进度和例行都用主机的数据（任务、`list_progress`、定时任务表，m2-spec D-48），不经过这里；
// 这里的两个本地池和主机的数据在 [TaskProgressSnapshot.collect] 里合成一份。
// 本地池只有这一份，AppState 通过 [AppState.localProgressRuns] 等只读门面转出去，不另存副本。

import 'dart:async';

import 'package:flutter/foundation.dart';

import 'l10n/l10n.dart';
import 'star_map.dart';
import 'ui/shell/celestial_body.dart';
import 'ui/shell/task_progress.dart';

class LocalTaskProgress {
  LocalTaskProgress({required this._agentName, required this._roleName, required this._onChanged});

  final String Function(String id) _agentName;
  final String Function(String id) _roleName;

  /// 本地池变了时通知界面（AppState 传自己的 `notifyListeners`）。
  final VoidCallback _onChanged;

  final _runs = <TaskProgressItem>[];
  final _routines = <DailyRoutineItem>[];

  /// 演示模式是否已完成首轮并发进度与每日例行注入（挂在全局，避免跨 980px 缩放重复注入）。
  bool demoSeeded = false;

  /// 本地池的同步端口（演示模式用，默认空实现，不向主机发请求）。真实主机的任务、例行走任务页和定时任务页。
  TaskProgressSyncPort syncPort = const NoopTaskProgressSyncPort();

  List<TaskProgressItem> get runs => List.unmodifiable(_runs);
  List<DailyRoutineItem> get routines => List.unmodifiable(_routines);

  /// 删掉一位员工时，把他在本地池里的并发任务和例行一起去掉。不通知，调用方改完别的再一起通知。
  void forgetAgent(String agentId) {
    _runs.removeWhere((r) => r.agentId == agentId);
    _routines.removeWhere((r) => r.agentId == agentId);
  }

  /// 派发一条新并发任务（立即按最新时间戳压入顶部最左侧头位）。
  TaskProgressItem dispatch(CreateTaskProgressDraft draft, {required List<BotBody> bodies, int? nowMs}) {
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    final body = _bodyById(bodies, draft.agentId);
    final style = body != null ? CelestialStyle.fromCelestial(body.celestial) : CelestialStyle.oceanic;
    final name = body?.agent.name ?? _agentName(draft.agentId);
    final role = body == null || body.agent.role == 'demo' ? tr('数字员工') : _roleName(body.agent.role);
    final item = TaskProgressItem(
      id: 'local-run-$ts-${_runs.length}',
      title: draft.title.trim(),
      agentId: draft.agentId,
      agentName: name,
      celestial: style,
      roleLabel: role,
      kind: TaskTrackKind.adhoc,
      stage: TaskRunStage.running,
      progress: 0.18,
      stepIndex: 1,
      stepTotal: 4,
      stepSummary: draft.stepSummary.isNotEmpty ? draft.stepSummary : tr('第 1/4 步 · 已派发并开始执行'),
      etaMinutes: draft.estimatedMinutes.clamp(1, 240),
      dueMs: draft.dueMs,
      createdAtMs: ts,
      startedAtMs: ts,
      source: TaskProgressSource.localDemo,
    );
    _runs.insert(0, item);
    _onChanged();
    unawaited(syncPort.syncDispatched(item));
    return item;
  }

  /// 新增一条每日固定例行（立即追加到下缘 3.5px 护盾例行轨）。
  DailyRoutineItem addRoutine(CreateTaskProgressDraft draft, {required List<BotBody> bodies, int? nowMs}) {
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    final body = _bodyById(bodies, draft.agentId);
    final style = body != null ? CelestialStyle.fromCelestial(body.celestial) : CelestialStyle.ringed;
    final name = body?.agent.name ?? _agentName(draft.agentId);
    final mins = parseTimeOfDayMinutes(draft.timeOfDay);
    final hh = (mins ~/ 60).toString().padLeft(2, '0');
    final mm = (mins % 60).toString().padLeft(2, '0');
    final routine = DailyRoutineItem(
      id: 'local-routine-$ts-${_routines.length}',
      title: draft.title.trim(),
      cron: '${mins % 60} ${mins ~/ 60} * * *',
      timeLabel: '$hh:$mm',
      sortMinutesOfDay: mins,
      agentId: draft.agentId,
      roleId: body?.agent.role,
      agentName: name,
      celestial: style,
      status: RoutineStatus.upcoming,
      avgMinutes: draft.estimatedMinutes.clamp(1, 120),
      detail: tr('每日 {hh}:{mm} 自动触发 · 均耗 ~{estimatedMinutes} 分钟', {
        'hh': hh,
        'mm': mm,
        'estimatedMinutes': draft.estimatedMinutes,
      }),
      enabled: true,
      source: TaskProgressSource.localDemo,
    );
    _routines.add(routine);
    _onChanged();
    unawaited(syncPort.syncRoutineSaved(routine));
    return routine;
  }

  /// 立即触发一条本地例行：在顶部最左压入运行段（演示模式用）。
  void triggerRoutine(DailyRoutineItem item, {int? nowMs}) {
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    final rIdx = _routines.indexWhere((r) => r.id == item.id);
    if (rIdx >= 0) {
      _routines[rIdx] = _routines[rIdx].copyWith(
        status: RoutineStatus.running,
        detail: item.avgMinutes != null
            ? tr('已手动触发 · 正在执行中（预计 ~{avgMinutes}m）', {'avgMinutes': item.avgMinutes})
            : tr('已手动触发 · 正在执行中'),
      );
    }
    _runs.removeWhere((x) => x.scheduleId == item.id && x.stage != TaskRunStage.done);
    final run = TaskProgressItem(
      id: 'local-routine-run-${item.id}-$ts',
      title: item.title,
      agentId: item.agentId ?? '',
      agentName: item.agentName,
      celestial: item.celestial,
      roleLabel: tr('每日固定例行'),
      kind: TaskTrackKind.routine,
      stage: TaskRunStage.running,
      progress: 0.24,
      stepIndex: 1,
      stepTotal: 4,
      stepSummary: tr('第 1/4 步 · 例行任务已启动'),
      etaMinutes: item.avgMinutes?.clamp(1, 120),
      createdAtMs: ts,
      startedAtMs: ts,
      scheduleId: item.id,
      source: TaskProgressSource.localDemo,
    );
    _runs.insert(0, run);
    _onChanged();
    unawaited(syncPort.syncRoutineTriggered(item));
  }

  /// 本地演示闭环：把某条并发任务标记完成（同步更新关联例行槽为绿色完成）。
  void complete(String id, {int? nowMs}) {
    final idx = _runs.indexWhere((x) => x.id == id);
    if (idx < 0) return;
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    final cur = _runs[idx];
    final dur = ((ts - cur.startedAtMs) / 60000).round().clamp(1, 180);
    final next = cur.copyWith(
      stage: TaskRunStage.done,
      progress: 1.0,
      stepIndex: cur.stepTotal,
      stepSummary: tr('已完成交付'),
      clearEta: true,
      clearBlocked: true,
      completedAtMs: ts,
      durationMinutes: dur,
    );
    _runs[idx] = next;
    if (cur.scheduleId != null) {
      final rIdx = _routines.indexWhere((r) => r.id == cur.scheduleId);
      if (rIdx >= 0) {
        _routines[rIdx] = _routines[rIdx].copyWith(
          status: RoutineStatus.done,
          lastDurationMinutes: dur,
          detail: tr('今日已完成（用时 {dur}m）', {'dur': dur}),
        );
      }
    }
    _onChanged();
    unawaited(syncPort.syncUpdated(next));
  }

  /// 本地演示闭环：解除一条受阻任务的阻塞并恢复推进。
  void unblock(String id) {
    final idx = _runs.indexWhere((x) => x.id == id);
    if (idx < 0) return;
    final cur = _runs[idx];
    final next = cur.copyWith(
      stage: TaskRunStage.running,
      progress: (cur.progress + 0.16).clamp(0.45, 0.85),
      stepIndex: (cur.stepIndex + 1).clamp(1, cur.stepTotal),
      stepSummary: tr('已解除阻塞，恢复并发执行'),
      etaMinutes: 8,
      clearBlocked: true,
    );
    _runs[idx] = next;
    _onChanged();
    unawaited(syncPort.syncUpdated(next));
  }

  /// 演示模式首次进入时，按当前在轨星球自动注入一组并发任务 + 5 项每日固定例行，方便实机立即预览。
  void seedDemo(List<BotBody> bodies, {int? nowMs}) {
    if (demoSeeded || bodies.isEmpty) return;
    demoSeeded = true;
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;

    final b0 = bodies[0];
    final b1 = bodies.length > 1 ? bodies[1] : b0;
    final b2 = bodies.length > 2 ? bodies[2] : b1;
    final b3 = bodies.length > 3 ? bodies[3] : b0;

    final s0 = CelestialStyle.fromCelestial(b0.celestial);
    final s1 = CelestialStyle.fromCelestial(b1.celestial);
    final s2 = CelestialStyle.fromCelestial(b2.celestial);
    final s3 = CelestialStyle.fromCelestial(b3.celestial);

    _routines.addAll([
      DailyRoutineItem(
        id: 'demo-rt-morning',
        title: tr('中转站早巡检'),
        cron: '0 8 * * *',
        timeLabel: '08:00',
        sortMinutesOfDay: 8 * 60,
        agentId: b1.agent.id,
        agentName: b1.agent.name,
        celestial: s1,
        status: RoutineStatus.done,
        avgMinutes: 5,
        lastDurationMinutes: 5,
        detail: tr('已于 08:05 正常完成（用时 5m）'),
        enabled: true,
        source: TaskProgressSource.localDemo,
      ),
      DailyRoutineItem(
        id: 'demo-rt-data',
        title: tr('公开数据校核'),
        cron: '30 9 * * 1-5',
        timeLabel: '09:30',
        sortMinutesOfDay: 9 * 60 + 30,
        agentId: b1.agent.id,
        agentName: b1.agent.name,
        celestial: s1,
        status: RoutineStatus.done,
        avgMinutes: 4,
        lastDurationMinutes: 4,
        detail: tr('已于 09:34 正常完成（用时 4m）'),
        enabled: true,
        source: TaskProgressSource.localDemo,
      ),
      DailyRoutineItem(
        id: 'demo-rt-prices',
        title: tr('模型价格目录校对'),
        cron: '20 14 * * *',
        timeLabel: '14:20',
        sortMinutesOfDay: 14 * 60 + 20,
        agentId: b1.agent.id,
        agentName: b1.agent.name,
        celestial: s1,
        status: RoutineStatus.running,
        avgMinutes: 6,
        detail: tr('正在执行中 · 预计还剩 ~2m（80%）'),
        enabled: true,
        source: TaskProgressSource.localDemo,
      ),
      DailyRoutineItem(
        id: 'demo-rt-rates',
        title: tr('盘后利率纪要'),
        cron: '0 17 * * 1-5',
        timeLabel: '17:00',
        sortMinutesOfDay: 17 * 60,
        agentId: b3.agent.id,
        agentName: b3.agent.name,
        celestial: s3,
        status: RoutineStatus.upcoming,
        avgMinutes: 10,
        detail: tr('17:00 自动触发 · 历史均耗 ~10m'),
        enabled: true,
        source: TaskProgressSource.localDemo,
      ),
      DailyRoutineItem(
        id: 'demo-rt-nightly',
        title: tr('每日用量与报错晚报'),
        cron: '0 23 * * *',
        timeLabel: '23:00',
        sortMinutesOfDay: 23 * 60,
        agentId: b1.agent.id,
        agentName: b1.agent.name,
        celestial: s1,
        status: RoutineStatus.upcoming,
        avgMinutes: 6,
        detail: tr('23:00 自动触发 · 历史均耗 ~6m'),
        enabled: true,
        source: TaskProgressSource.localDemo,
      ),
    ]);

    _runs.addAll([
      TaskProgressItem(
        id: 'demo-run-cpi',
        title: tr('写 10 月 CPI 点评'),
        agentId: b0.agent.id,
        agentName: b0.agent.name,
        celestial: s0,
        roleLabel: b0.agent.role == 'demo' ? tr('宏观研究') : _roleName(b0.agent.role),
        kind: TaskTrackKind.adhoc,
        stage: TaskRunStage.running,
        progress: 0.68,
        stepIndex: 3,
        stepTotal: 4,
        stepSummary: tr('第 3/4 步 · 撰写结论与图表'),
        etaMinutes: 14,
        dueMs: ts + 3 * 3600 * 1000,
        createdAtMs: ts - 5000,
        startedAtMs: ts - 18 * 60000,
        subAgentNotes: [tr('检索兵 ✓'), tr('核对兵 ✓')],
        source: TaskProgressSource.localDemo,
      ),
      TaskProgressItem(
        id: 'demo-run-prices',
        title: tr('模型价格目录校对'),
        agentId: b1.agent.id,
        agentName: b1.agent.name,
        celestial: s1,
        roleLabel: b1.agent.role == 'demo' ? tr('运维测试') : _roleName(b1.agent.role),
        kind: TaskTrackKind.routine,
        stage: TaskRunStage.running,
        progress: 0.80,
        stepIndex: 3,
        stepTotal: 4,
        stepSummary: tr('通常耗时 6m · 已运行 4m'),
        etaMinutes: 2,
        createdAtMs: ts - 18000,
        startedAtMs: ts - 4 * 60000,
        scheduleId: 'demo-rt-prices',
        subAgentNotes: [tr('巡检兵 运行中')],
        source: TaskProgressSource.localDemo,
      ),
      TaskProgressItem(
        id: 'demo-run-spread',
        title: tr('补拉美债利差历史'),
        agentId: b2.agent.id,
        agentName: b2.agent.name,
        celestial: s2,
        roleLabel: b2.agent.role == 'demo' ? tr('量化数据') : _roleName(b2.agent.role),
        kind: TaskTrackKind.adhoc,
        stage: TaskRunStage.blocked,
        progress: 0.38,
        stepIndex: 2,
        stepTotal: 4,
        stepSummary: tr('卡在第 2/4 步 · 缺少 FRED API Key'),
        blockedMinutes: 38,
        createdAtMs: ts - 360000,
        startedAtMs: ts - 45 * 60000,
        subAgentNotes: [tr('校对兵 暂停')],
        source: TaskProgressSource.localDemo,
      ),
    ]);

    _onChanged();
  }

  BotBody? _bodyById(List<BotBody> bodies, String id) {
    for (final b in bodies) {
      if (b.agent.id == id) return b;
    }
    return null;
  }
}
