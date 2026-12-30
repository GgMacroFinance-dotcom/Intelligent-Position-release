// 在原生字体下检查英文天穹。假主机、内存存储，不连接真实主机或读取用户设置。
// flutter test integration_test/english_layout_test.dart -d macos
import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:ip_app/src/l10n/l10n.dart';

import '../test/harness.dart';

Harness demo() {
  final h = Harness();
  h.host.handlers['list_roles'] = (_) => [
    for (final id in ['lead', 'research'])
      {
        'id': id,
        'name': id == 'lead' ? 'Operations' : 'Research',
        'description': 'Market reports',
        'coordinator': id == 'lead',
        'model': {'default': 'fake/primary'},
      },
  ];
  h.host.handlers['list_agents'] = (_) => [
    {'id': 'chief', 'name': 'Alex', 'role': 'lead'},
    for (final id in ['Taylor', 'Morgan', 'Chris', 'Robin']) {'id': id.toLowerCase(), 'name': id, 'role': 'research'},
  ];
  h.host.handlers['list_approvals'] = (_) => [
    {
      'id': 'a1',
      'question': 'Run this command?',
      'options': [
        {'label': 'Approve', 'consequence': 'Allow once'},
        {'label': 'Deny', 'consequence': 'Skip'},
      ],
      'reason': 'git push origin main',
      'created_at_ms': DateTime.now().millisecondsSinceEpoch,
      'subject': {'kind': 'action_approval', 'agent_id': 'taylor', 'thread_id': 't1', 'tool': 'codex.shell'},
      'state': {'state': 'pending'},
    },
  ];
  h.host.handlers['list_threads'] = (_) => <Object>[];
  h.host.handlers['list_model_slots'] = (_) => [
    {
      'name': 'fake',
      'images': true,
      'models': [
        {
          'model': 'fake/primary',
          'priced': false,
          'roles': ['research'],
          'agents': <Object>[],
        },
      ],
    },
  ];
  h.host.handlers['who_am_i'] = (_) => {
    'device': {'id': 'd1', 'name': 'Work', 'scope': 'admin', 'paired_at_ms': 1, 'last_seen_ms': 1, 'online': true},
    'scope': 'admin',
  };
  h.host.handlers['list_nodes'] = (_) => [
    for (final node in [('local', 'London'), ('remote', 'International research and operations workspace')])
      {
        'id': node.$1,
        'name': node.$2,
        'labels': <Object>[],
        'state': 'online',
        'is_hub': node.$1 == 'local',
        'joined_at_ms': 1,
        'last_seen_ms': 1,
      },
  ];
  return h;
}

void addReviews(Harness h) {
  for (final name in ['Taylor', 'Morgan', 'Chris']) {
    h.state.triggerDemoCompletionApproval(
      agentId: name.toLowerCase(),
      agentName: name,
      taskTitle: 'Quarterly report ready',
      summary: 'Review the updated revenue forecast.',
    );
  }
}

Finder key(String name) => find.byKey(ValueKey(name));

void singleLine(WidgetTester tester, Finder target) {
  final paragraph = tester.renderObject<RenderParagraph>(find.descendant(of: target, matching: find.byType(RichText)));
  final text = paragraph.text.toPlainText();
  expect(paragraph.size.width + 1, greaterThanOrEqualTo(paragraph.getMaxIntrinsicWidth(double.infinity)), reason: text);
}

Future<void> tap(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  final widths = Platform.isIOS || Platform.isAndroid ? [375, 390] : [1280, 900, 600, 375, 390];
  // CI 用 simctl 直接启动测试包。只有两个宽度都实际跑完才报告成功，不依赖调试服务发现。
  if (Platform.isIOS && const bool.fromEnvironment('LAYOUT_SIMULATOR')) {
    // 模拟器可能在首个用例中途启用系统语义。提前开启，让每次句柄检查都有稳定的起点。
    setUpAll(() {
      binding.platformDispatcher.semanticsEnabledTestValue = true;
    });
    tearDownAll(binding.platformDispatcher.clearSemanticsEnabledTestValue);
    unawaited(
      binding.allTestsPassed.future.then((passed) {
        final results = binding.results;
        final complete = widths.every((w) => results['English shell at $w'] == 'success');
        final report = File('${Directory.systemTemp.path}/english-layout.txt');
        report.writeAsStringSync(passed && complete ? 'passed 375 390' : 'failed: $results');
      }),
    );
  }
  for (final width in widths) {
    testWidgets('English shell at $width', (tester) async {
      final h = demo();
      await h.savePaired();
      appLanguage.value = AppLanguage.en;
      final size = Size(width.toDouble(), width == 375 ? 812 : 844);
      await binding.setSurfaceSize(size);
      addTearDown(() async {
        await binding.setSurfaceSize(null);
        appLanguage.value = AppLanguage.zh;
      });
      // 刘海和底部横条的安全区以物理像素上报，固定逻辑宽度时仍要保留设备倍率。
      final ratio = tester.view.devicePixelRatio;
      final safe = EdgeInsets.fromViewPadding(tester.view.padding, ratio);
      await h.start(tester, size: size, devicePixelRatio: ratio);
      final context = tester.element(key('create-bot-bubble'));
      expect(MediaQuery.sizeOf(context), size);
      expect(MediaQuery.paddingOf(context), safe);
      addReviews(h);
      h.host.event({'type': 'turn_started', 'agent_id': 'robin', 'thread_id': 't12'});
      await tester.pumpAndSettle();

      final dock = tester.getRect(key('approval-dock-capsule'));
      expect(dock.size, const Size(222, 38));
      expect(dock.overlaps(tester.getRect(key('create-bot-bubble'))), isFalse);
      expect(dock.overlaps(tester.getRect(key('panel-bubble'))), isFalse);
      singleLine(tester, find.text(tr('完成 · 待审批')));
      singleLine(tester, key('footer-status-text'));
      if (width < 600) {
        final footer = tester.getRect(key('compact-footer'));
        expect(footer.width, width - 32);
        for (final item in ['footer-status', 'create-bot-bubble', 'panel-bubble']) {
          expect(tester.getCenter(key(item)).dy, closeTo(footer.center.dy, 1));
        }
      }
      await tap(tester, key('inbox-widget-compact'));
      await tap(tester, key('inbox-light-tab-red'));
      expect(key('action-approval-badge'), findsOneWidget);
      singleLine(tester, find.text('codex.shell'));
      for (final tab in ['Urgent 1', 'Pending 3', 'Updates 0']) {
        singleLine(tester, find.text(tab));
      }
      await tap(tester, key('inbox-light-tab-yellow'));
      expect(key('inbox-completion-approve-taylor'), findsOneWidget);
      expect(key('inbox-completion-reject-taylor'), findsOneWidget);
      await tap(tester, key('inbox-widget-close'));

      await tap(tester, key('top-task-hud-trigger'));
      expect(tester.getRect(key('squad-progress-panel')).right, lessThanOrEqualTo(width.toDouble()));
      singleLine(tester, find.text('Idle 3'));
      await tap(tester, key('progress-panel-close'));

      await tap(tester, key('create-bot-bubble'));
      expect(key('node-picker'), findsOneWidget);
      final modal = tester.getRect(key('create-bot-modal'));
      expect(tester.getRect(key('create-bot-submit')).right, lessThanOrEqualTo(modal.right));
      singleLine(tester, find.text('Role & options'));
      await tap(tester, key('create-bot-advanced-toggle'));
      await tap(tester, key('create-bot-role-mode-new'));
      await tester.ensureVisible(key('create-bot-tools-switch'));
      await tester.pumpAndSettle();
      singleLine(tester, find.text('Upgrade model'));
      await tap(tester, find.byTooltip('Close').first);

      await tap(tester, key('approval-dock-capsule'));
      await tap(tester, key('popover-completion-row-taylor'));
      final banner = tester.getRect(key('agent-completion-banner-taylor'));
      for (final action in ['approve', 'reject']) {
        final button = tester.getRect(key('agent-completion-$action-taylor'));
        expect(button.right, lessThanOrEqualTo(banner.right));
        expect(button.bottom, lessThanOrEqualTo(banner.bottom));
        expect(button.overlaps(tester.getRect(find.text('Quarterly report ready').first)), isFalse);
      }
      expect(key('agent-pause-taylor'), findsOneWidget);
      h.host.event({'type': 'turn_started', 'agent_id': 'taylor', 'thread_id': 't1'});
      await tester.pumpAndSettle();
      await tester.tap(key('composer-stop'));
      await tester.pump();
      singleLine(tester, find.text('Confirm stop'));
      expect(h.host.requests.where((r) => r['type'] == 'stop_agent'), isEmpty);
      await tap(tester, find.byTooltip(tr('展开员工详情')).first);
      for (final tab in ['Overview', 'Activity', 'Advanced']) {
        singleLine(tester, find.text(tab).first);
      }
      expect(find.text('Earth Earth'), findsNothing);
      await h.stop(tester);
    });
  }
}
