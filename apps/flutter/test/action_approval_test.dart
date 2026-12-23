// 高危操作审批卡片（m2-spec D-67，issue #230）：红灯里排最前、红色“高危操作”徽章、等宽的工具名和操作详情、
// “批准”是实心红色主按钮。待办页和左上角待办都查。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_host.dart';
import 'harness.dart';

Map<String, Object?> _action(String id, {bool pending = true}) => {
  'id': id,
  'question': '小宏 要执行 shell，批准吗？',
  'options': [
    {'label': '批准', 'consequence': '执行这一次'},
    {'label': '拒绝', 'consequence': '不执行'},
  ],
  'recommended': null,
  'reason': 'git push origin main\n10 分钟内没人批准就按拒绝处理',
  'subject': {'kind': 'action_approval', 'agent_id': 'macro-1', 'thread_id': 't9', 'tool': 'shell'},
  'state': pending ? {'state': 'pending'} : {'state': 'resolved', 'choice': 0, 'by': '张三的手机', 'at_ms': 2000},
  // 比员工提问晚来，也要排在前面。
  'created_at_ms': 2000,
};

Harness _withAction() {
  final h = Harness();
  h.host.handlers['list_approvals'] = (_) => [approval('a1', kind: 'agent_question'), _action('a2')];
  h.host.handlers['resolve_approval'] = (req) => _action('a2', pending: false);
  return h;
}

void main() {
  testWidgets('待办页：高危卡片排在员工提问前面，徽章、工具名、操作详情都在，批准是红色主按钮', (tester) async {
    final h = _withAction();
    await h.savePaired();
    await h.start(tester);
    await h.openPanel(tester, '待办');

    expect(find.byKey(const ValueKey('action-approval-badge')), findsOneWidget);
    expect(find.text('高危操作'), findsOneWidget);
    expect(
      find.descendant(of: find.byKey(const ValueKey('action-approval-tool')), matching: find.text('shell')),
      findsOneWidget,
    );
    expect(find.textContaining('git push origin main'), findsOneWidget);
    expect(find.text('员工这一轮停着等你，到时限没人批准就按拒绝处理。'), findsOneWidget);

    // 高危的排最前：比员工提问晚来也在上面。
    final actionY = tester.getTopLeft(find.text('小宏 要执行 shell，批准吗？')).dy;
    final questionY = tester.getTopLeft(find.text('这条消息该交给谁？')).dy;
    expect(actionY, lessThan(questionY));

    // “批准”是实心红色，“拒绝”还是描边按钮。
    final approve = find.byKey(const ValueKey('action-approval-approve'));
    expect(approve, findsOneWidget);
    expect(find.descendant(of: approve, matching: find.text('批准')), findsOneWidget);
    expect(find.widgetWithText(OutlinedButton, '拒绝'), findsOneWidget);

    await tester.tap(approve);
    await tester.pumpAndSettle();
    final req = h.host.requests.lastWhere((r) => r['type'] == 'resolve_approval');
    expect(req, containsPair('approval_id', 'a2'));
    expect(req, containsPair('choice', 0));
    await h.stop(tester);
  });

  testWidgets('左上角待办：高危卡片在红灯第一张，带徽章和工具名，标题写员工停着等你批准', (tester) async {
    final h = _withAction();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));

    await tester.tap(find.byKey(const ValueKey('inbox-widget-compact')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inbox-light-tab-red')));
    await tester.pumpAndSettle();

    final card = find.byKey(const ValueKey('inbox-a-a2'));
    expect(card, findsOneWidget);
    expect(find.descendant(of: card, matching: find.byKey(const ValueKey('action-approval-badge'))), findsOneWidget);
    expect(find.descendant(of: card, matching: find.text('shell')), findsOneWidget);
    expect(find.descendant(of: card, matching: find.textContaining('停着等你批准')), findsOneWidget);
    expect(tester.getTopLeft(card).dy, lessThan(tester.getTopLeft(find.byKey(const ValueKey('inbox-a-a1'))).dy));
    // 员工提问的卡片不带徽章。
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('inbox-a-a1')),
        matching: find.byKey(const ValueKey('action-approval-badge')),
      ),
      findsNothing,
    );
    await h.stop(tester);
  });
}
