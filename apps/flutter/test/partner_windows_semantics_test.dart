// Windows Partner 的无障碍树。只检查最终送到引擎的节点和遍历关系，
// find.byType 或 RenderObject 的父子关系看不到 OverlayPortal 序列化时产生的孤儿。
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/product.dart' show kPersonal;

import 'fake_host.dart';
import 'harness.dart';
import 'local_mode_test.dart' show FakeKernel;

class _Binding extends AutomatedTestWidgetsFlutterBinding {
  final tree = <int, List<int>>{};
  final sliderActions = <int, int>{};
  final errors = <String>[];
  String phase = '启动';

  @override
  ui.SemanticsUpdateBuilder createSemanticsUpdateBuilder() => _RecordingBuilder(this);

  void check(Map<int, List<int>> changes) {
    // 引擎每次只收到增量。只保留上帧仍然可达的节点，再合并本帧。
    tree.addAll(changes);
    final reached = <int>{};
    void visit(int id) {
      if (!reached.add(id)) {
        errors.add('$phase 重复访问节点 $id');
        return;
      }
      final children = tree[id];
      if (children == null) {
        errors.add('$phase 引用了不存在的节点 $id');
        return;
      }
      children.forEach(visit);
    }

    if (tree.isEmpty) return;
    visit(0);
    for (final id in changes.keys.where((id) => !reached.contains(id))) {
      errors.add('$phase 孤立节点 $id');
    }
    tree.removeWhere((id, _) => !reached.contains(id));
    sliderActions.removeWhere((id, _) => !reached.contains(id));
  }
}

class _RecordingBuilder extends Fake implements ui.SemanticsUpdateBuilder {
  _RecordingBuilder(this.binding);

  final _Binding binding;
  final _delegate = ui.SemanticsUpdateBuilder();
  final _changes = <int, List<int>>{};

  // 转发原始参数，让真实 builder 继续工作，不复制 SDK 的整份 updateNode 参数表。
  @override
  dynamic noSuchMethod(Invocation invocation) {
    final args = invocation.namedArguments;
    if (invocation.memberName == #updateNode) {
      final id = args[#id] as int;
      _changes[id] = List<int>.of(args[#childrenInTraversalOrder] as List<int>);
      if ((args[#flags] as ui.SemanticsFlags).isSlider) {
        binding.sliderActions[id] = args[#actions] as int;
      } else {
        binding.sliderActions.remove(id);
      }
      return Function.apply(_delegate.updateNode, const [], args);
    }
    if (invocation.memberName == #updateCustomAction) {
      return Function.apply(_delegate.updateCustomAction, const [], args);
    }
    return super.noSuchMethod(invocation);
  }

  @override
  ui.SemanticsUpdate build() {
    binding.check(_changes);
    return _delegate.build();
  }
}

void main() {
  final binding = _Binding();
  testWidgets(
    'Windows 个人版切换员工、聚焦和流式回复时语义树保持连通',
    (tester) async {
      final h = Harness(kernel: FakeKernel()..instant = true);
      h.host.handlers['list_roles'] = (_) => [
        {
          'id': 'coord',
          'name': '协调员',
          'description': 'd',
          'model': {'default': 'fake/m'},
          'coordinator': true,
        },
        {
          'id': 'math',
          'name': '初中数学',
          'description': 'd',
          'model': {'default': 'fake/m'},
        },
      ];
      h.host.handlers['list_agents'] = (_) => [
        {'id': 'coord-1', 'name': '小协', 'role': 'coord'},
        {'id': 'math-1', 'name': '小算', 'role': 'math'},
      ];
      h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
      h.host.handlers['list_threads'] = (_) => <Object>[];
      h.host.handlers['send'] = (req) => {
        'message': message('m2', 't2', human: '我', text: req['text'] as String, at: 2000),
        'agent_id': 'math-1',
        'decision': null,
        'approval_id': null,
      };
      await h.saveModel();
      h.secrets.values['local.mode'] = 'on';
      await h.start(tester, size: const Size(1269, 684));

      binding.phase = '打开协调员';
      await tester.tap(find.byKey(const ValueKey('sun')));
      await tester.pumpAndSettle();
      binding.phase = '切换到小算';
      await tester.tap(find.byKey(const ValueKey('planet-math-1')));
      await tester.pumpAndSettle();
      expect(binding.tree.length, greaterThan(1));
      final slider = find.byKey(const ValueKey('agent-importance-slider-math-1'));
      expect(slider, findsOneWidget);
      expect(binding.errors, isEmpty);
      final actions = binding.sliderActions.values.single;
      expect(actions & ui.SemanticsAction.increase.index, isNonZero);
      expect(actions & ui.SemanticsAction.decrease.index, isNonZero);

      binding.phase = '聚焦并输入';
      final field = find.byType(TextField).last;
      await tester.tap(field);
      await tester.pumpAndSettle();
      await tester.enterText(field, '数学题');
      await tester.pumpAndSettle();
      binding.phase = '发送';
      await tester.tap(find.byTooltip('发送').last);
      await tester.pumpAndSettle();
      expect(h.state.threadId, 't2');
      binding.phase = '流式回复';
      h.host.event({'type': 'turn_started', 'agent_id': 'math-1', 'thread_id': 't2'});
      for (final line in ['先', '把', '式子', '展开。', '\n\n **检查**']) {
        h.host.event({'type': 'delta', 'agent_id': 'math-1', 'thread_id': 't2', 'text': line});
        await tester.pump(const Duration(milliseconds: 120));
      }
      h.host.event({'type': 'message', 'message': message('m3', 't2', agent: 'math-1', text: '先把式子展开。', at: 3000)});
      await tester.pump(const Duration(milliseconds: 180));
      expect(h.state.messages.last.id, 'm3');
      await h.stop(tester);
      expect(binding.errors, isEmpty);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.windows),
    skip: !kPersonal,
  );
}
