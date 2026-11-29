// 主机配的模型槽（m2-spec D-53，backlog F-23 ⑭）：管理设备连上就拉，改岗位、新建 Bot、建小兵时能从里面挑；
// 日常设备、旧主机不拉，表单照旧手填。按员工的账和员工能力的解析。跑在假主机上。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/protocol/models.dart';

import 'harness.dart';

Map<String, Object?> _admin(Object? _) => {
  'device': {'id': 'd1', 'name': '张三的电脑', 'scope': 'admin', 'paired_at_ms': 1, 'last_seen_ms': 1, 'online': true},
  'scope': 'admin',
};

List<Map<String, Object?>> _slots(Object? _) => [
  {
    'name': 'fake',
    'images': true,
    'max_concurrency': 4,
    'models': [
      {
        'model': 'fake/m',
        'priced': false,
        'roles': ['macro'],
        'agents': <Object>[],
      },
      {'model': 'fake/big', 'priced': true, 'roles': <Object>[], 'agents': <Object>[]},
    ],
  },
  {'name': 'local', 'images': false, 'models': <Object>[]},
];

int _count(Harness h, String type) => h.host.requests.where((r) => r['type'] == type).length;

void main() {
  testWidgets('管理设备连上就拉模型槽，改岗位时从里面挑一个填进去', (tester) async {
    final h = Harness();
    h.host.handlers.addAll({'who_am_i': _admin, 'list_model_slots': _slots});
    await h.savePaired();
    await h.start(tester);
    expect(_count(h, 'list_model_slots'), 1);
    expect(h.state.modelSlots.map((e) => e.name), ['fake', 'local']);
    expect(h.state.modelSlots.first.maxConcurrency, 4);
    expect(h.state.modelSlots.first.models.last.priced, isTrue);

    await tester.tap(find.text('岗位'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('edit-role-macro')));
    await tester.pumpAndSettle();
    // 默认模型和升级模型各有一个。
    expect(find.byKey(const ValueKey('model-slot-picker')), findsNWidgets(2));
    await tester.tap(find.byKey(const ValueKey('model-slot-picker')).first);
    await tester.pumpAndSettle();
    expect(find.text('fake · 能看图 · 同时 4 个'), findsOneWidget);
    expect(find.text('没配价格，设了预算的岗位不能用 · 岗位在用：macro'), findsOneWidget);
    expect(find.text('没列出模型，照 local/<模型> 手填'), findsOneWidget);
    await tester.tap(find.text('fake/big'));
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(find.byKey(const ValueKey('role-model')));
    expect(field.controller!.text, 'fake/big');

    // 组织变了（谁在用哪个模型跟着变）：重拉一次。
    h.host.event({
      'type': 'org_changed',
      'roles': [
        {
          'id': 'macro',
          'name': '宏观研究',
          'description': '宏观研报',
          'model': {'default': 'fake/big', 'escalate': null},
          'budget_per_day_usd': null,
        },
      ],
      'agents': [
        {'id': 'macro-1', 'role': 'macro', 'name': '宏观研究员'},
      ],
    });
    await tester.pumpAndSettle();
    expect(_count(h, 'list_model_slots'), 2);
    await h.stop(tester);
  });

  testWidgets('新建 Bot 的新岗位：默认模型从主机的列表里挑', (tester) async {
    final h = Harness();
    h.host.handlers.addAll({'who_am_i': _admin, 'list_model_slots': _slots});
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    await tester.tap(find.byKey(const ValueKey('create-bot-bubble')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('create-bot-advanced-toggle')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byKey(const ValueKey('create-bot-role-mode-new')));
    await tester.tap(find.byKey(const ValueKey('create-bot-role-mode-new')));
    await tester.pumpAndSettle();
    final picker = find.byKey(const ValueKey('model-slot-picker'));
    expect(picker, findsNWidgets(2), reason: '默认模型和升级模型各一个');
    await tester.ensureVisible(picker.first);
    await tester.tap(picker.first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('fake/big'));
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(
      find.descendant(of: find.byKey(const ValueKey('create-bot-model-input')), matching: find.byType(TextField)),
    );
    expect(field.controller!.text, 'fake/big');
    await h.stop(tester);
  });

  testWidgets('日常设备不拉；旧主机不认这个请求时表单照旧手填，没有挑选按钮', (tester) async {
    final daily = Harness();
    daily.host.handlers['list_model_slots'] = _slots;
    await daily.savePaired();
    await daily.start(tester);
    expect(_count(daily, 'list_model_slots'), 0);
    expect(daily.state.modelSlots, isEmpty);
    await daily.stop(tester);

    final old = Harness();
    old.host.handlers['who_am_i'] = _admin;
    await old.savePaired();
    await old.start(tester);
    expect(_count(old, 'list_model_slots'), 1, reason: '问过，假主机不认');
    expect(old.state.modelSlots, isEmpty);
    await tester.tap(find.text('岗位'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('edit-role-macro')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('role-model')), findsOneWidget);
    expect(find.byKey(const ValueKey('model-slot-picker')), findsNothing);
    await old.stop(tester);
  });

  test('按员工的账、员工能力：新主机带上，旧主机不带时是空的', () {
    const zero = {'prompt_tokens': 0, 'completion_tokens': 0, 'cached_tokens': 0, 'cache_write_tokens': 0};
    final base = {
      'date': '2026-11-29',
      'roles': <String, Object>{},
      'routing_usd': 0,
      'tokens': <String, Object>{},
      'routing_tokens': zero,
    };
    expect(SpendToday.fromJson(base).byAgent, isEmpty);
    final spend = SpendToday.fromJson({
      ...base,
      'by_agent': {
        'macro-1': {
          'usd': 0.5,
          'tokens': {'prompt_tokens': 10, 'completion_tokens': 2, 'cached_tokens': 0, 'cache_write_tokens': 0},
        },
      },
    });
    expect(spend.byAgent['macro-1']!.usd, 0.5);
    expect(spend.byAgent['macro-1']!.tokens.promptTokens, 10);

    final old = Agent.fromJson({'id': 'a', 'role': 'r', 'name': 'x'});
    expect(old.toolsEnabled, isFalse);
    expect(old.engineKind, isNull);
    expect(old.mcpServers, isEmpty);
    final now = Agent.fromJson({
      'id': 'a',
      'role': 'r',
      'name': 'x',
      'tools_enabled': true,
      'engine_kind': 'codex',
      'mcp_servers': ['m'],
    });
    expect(now.toolsEnabled, isTrue);
    expect(now.engineKind, 'codex');
    expect(now.mcpServers, ['m']);
  });
}
