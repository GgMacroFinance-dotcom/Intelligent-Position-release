// 本地任务进度池（local_task_progress.dart）单独测：不用 AppState、不用主机。
// AppState 门面的全链路在 task_progress_test.dart 的“AppState 本地进度与例行闭环”。

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/local_task_progress.dart';
import 'package:ip_app/src/ui/shell/task_progress.dart';

class _RecordingPort implements TaskProgressSyncPort {
  final calls = <String>[];

  @override
  Future<void> syncDispatched(TaskProgressItem item) async => calls.add('dispatched ${item.title}');

  @override
  Future<void> syncUpdated(TaskProgressItem item) async => calls.add('updated ${item.id}');

  @override
  Future<void> syncRoutineSaved(DailyRoutineItem routine) async => calls.add('saved ${routine.title}');

  @override
  Future<void> syncRoutineTriggered(DailyRoutineItem routine) async => calls.add('triggered ${routine.id}');
}

void main() {
  late LocalTaskProgress pool;
  late int changes;
  late _RecordingPort port;

  setUp(() {
    changes = 0;
    port = _RecordingPort();
    pool = LocalTaskProgress(agentName: (id) => '员工$id', roleName: (id) => '岗位$id', onChanged: () => changes++)
      ..syncPort = port;
  });

  test('派发：没有星球时用名字回调，压到最前，通知一次并走同步端口', () {
    pool.dispatch(
      const CreateTaskProgressDraft(kind: TaskTrackKind.adhoc, title: '核对社融', agentId: 'a1', estimatedMinutes: 9),
      bodies: const [],
      nowMs: 1000,
    );
    pool.dispatch(
      const CreateTaskProgressDraft(kind: TaskTrackKind.adhoc, title: '写周报', agentId: 'a1', estimatedMinutes: 500),
      bodies: const [],
      nowMs: 2000,
    );
    expect(pool.runs.map((r) => r.title), ['写周报', '核对社融']);
    expect(pool.runs.first.agentName, '员工a1');
    expect(pool.runs.first.etaMinutes, 240, reason: '预计时长夹在 1 到 240 分钟');
    expect(changes, 2);
    expect(port.calls, ['dispatched 核对社融', 'dispatched 写周报']);
    expect(() => (pool.runs as List).add(pool.runs.first), throwsUnsupportedError, reason: '对外只读');
  });

  test('例行：同一条连点两次只留一段在跑，完成后例行标成完成', () {
    final routine = pool.addRoutine(
      const CreateTaskProgressDraft(
        kind: TaskTrackKind.routine,
        title: '晚报',
        agentId: 'a2',
        estimatedMinutes: 6,
        timeOfDay: '23:00',
      ),
      bodies: const [],
      nowMs: 1000,
    );
    expect(routine.cron, '0 23 * * *');
    pool.triggerRoutine(routine, nowMs: 2000);
    pool.triggerRoutine(routine, nowMs: 3000);
    expect(pool.runs.where((r) => r.scheduleId == routine.id).length, 1);
    expect(pool.routines.single.status, RoutineStatus.running);

    pool.complete(pool.runs.single.id, nowMs: 3000 + 5 * 60000);
    expect(pool.runs.single.stage, TaskRunStage.done);
    expect(pool.routines.single.status, RoutineStatus.done);
    expect(pool.routines.single.lastDurationMinutes, 5);
  });

  test('删员工：他的任务和例行一起去掉，别人的留着；不另发通知', () {
    for (final id in ['a1', 'a2']) {
      pool.dispatch(
        CreateTaskProgressDraft(kind: TaskTrackKind.adhoc, title: '任务$id', agentId: id, estimatedMinutes: 5),
        bodies: const [],
      );
      pool.addRoutine(
        CreateTaskProgressDraft(kind: TaskTrackKind.routine, title: '例行$id', agentId: id, estimatedMinutes: 5),
        bodies: const [],
      );
    }
    final before = changes;
    pool.forgetAgent('a1');
    expect(pool.runs.map((r) => r.agentId), ['a2']);
    expect(pool.routines.map((r) => r.agentId), ['a2']);
    expect(changes, before);
  });

  test('演示数据：没有星球时不注入，只注入一次', () {
    pool.seedDemo(const []);
    expect(pool.demoSeeded, isFalse);
    expect(pool.runs, isEmpty);
  });
}
