// 主机推的费用、报告、定时任务事件（m2-spec D-52，backlog F-23 ⑩）：推了就换上、不再在一轮结束后重拉；
// 旧主机不推，照旧重拉。跑在假主机上。

import 'package:flutter_test/flutter_test.dart';

import 'harness.dart';

Map<String, Object?> _spend(double usd) => {
  'date': '2026-11-28',
  'roles': {'macro': usd},
  'routing_usd': 0.0,
  'tokens': {
    'macro': {'prompt_tokens': 2000, 'completion_tokens': 100, 'cached_tokens': 0, 'cache_write_tokens': 0},
  },
  'routing_tokens': {'prompt_tokens': 0, 'completion_tokens': 0, 'cached_tokens': 0, 'cache_write_tokens': 0},
};

Map<String, Object?> _report(String agent, String name, int at) => {
  'agent_id': agent,
  'path': 'reports/$name',
  'bytes': 10,
  'modified_ms': at,
};

Map<String, Object?> _finished() => {
  'type': 'turn_finished',
  'agent_id': 'macro-1',
  'thread_id': 't1',
  'steps': 1,
  'usage': {'prompt_tokens': 10, 'completion_tokens': 1, 'cached_tokens': 0, 'cache_write_tokens': 0},
  'cost_usd': 0.0,
  'elapsed_ms': 100,
};

int _count(Harness h, String type) => h.host.requests.where((r) => r['type'] == type).length;

void main() {
  testWidgets('主机推费用和报告：换上推来的，一轮结束后不再重拉', (tester) async {
    final h = Harness();
    h.host.handlers['list_reports'] = (_) => [_report('macro-1', 'a.md', 100), _report('other', 'b.md', 50)];
    await h.savePaired();
    await h.start(tester);
    final spendCalls = _count(h, 'spend_today');
    final reportCalls = _count(h, 'list_reports');

    // 主机在 turn_finished 之前推费用，结束后推这位员工的报告。
    h.host.event({'type': 'spend_changed', 'spend': _spend(0.5)});
    h.host.event(_finished());
    h.host.event({
      'type': 'reports_changed',
      'agent_id': 'macro-1',
      'reports': [_report('macro-1', 'c.md', 300), _report('macro-1', 'a.md', 100)],
    });
    await tester.pump(const Duration(seconds: 2));
    expect(h.state.spend?.roles['macro'], 0.5);
    expect(h.state.reports.map((r) => r.path), [
      'reports/c.md',
      'reports/a.md',
      'reports/b.md',
    ], reason: '别的员工的留着，新改的在前');
    expect(_count(h, 'spend_today'), spendCalls, reason: '推了就不再拉');
    expect(_count(h, 'list_reports'), reportCalls);
    await h.stop(tester);
  });

  testWidgets('旧主机不推：一轮结束后照旧重拉费用和报告', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester);
    final spendCalls = _count(h, 'spend_today');
    final reportCalls = _count(h, 'list_reports');
    h.host.event(_finished());
    await tester.pump(const Duration(seconds: 2));
    expect(_count(h, 'spend_today'), spendCalls + 1);
    expect(_count(h, 'list_reports'), reportCalls + 1);
    await h.stop(tester);
  });

  testWidgets('定时任务变了：管理设备重拉定时任务表，日常设备不拉', (tester) async {
    final h = Harness();
    h.host.handlers['who_am_i'] = (_) => {
      'device': {'id': 'd1', 'name': '张三的电脑', 'scope': 'admin', 'paired_at_ms': 1, 'last_seen_ms': 1, 'online': true},
      'scope': 'admin',
    };
    var runs = 0;
    h.host.handlers['list_schedules'] = (_) => [
      {
        'spec': {
          'id': 'weekly',
          'description': '周报',
          'cron': '0 9 * * 1',
          'utc_offset': '+08:00',
          'to': null,
          'text': '写周报',
          'enabled': true,
        },
        'next_run_ms': 1000,
        'last_run': runs == 0 ? null : {'at_ms': 500, 'ok': true, 'detail': '已交给 macro-1', 'thread_id': 't9'},
      },
    ];
    await h.savePaired();
    await h.start(tester);
    expect(h.state.schedules.single.lastRun, isNull);
    final before = _count(h, 'list_schedules');
    runs = 1;
    h.host.event({'type': 'schedules_changed'});
    h.host.event({'type': 'schedules_changed'});
    await tester.pump(const Duration(seconds: 1));
    expect(_count(h, 'list_schedules'), before + 1, reason: '连着来的合并成一次');
    expect(h.state.schedules.single.lastRun, isNotNull);
    await h.stop(tester);

    final daily = Harness();
    await daily.savePaired();
    await daily.start(tester);
    daily.host.event({'type': 'schedules_changed'});
    await tester.pump(const Duration(seconds: 1));
    expect(_count(daily, 'list_schedules'), 0);
    await daily.stop(tester);
  });
}
