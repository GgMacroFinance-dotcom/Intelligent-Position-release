// 手机竖屏上的天穹外壳：轨道竖向拉开、待办挪到进度条下面、底栏一行、让开刘海和底部横条。

import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/orbit.dart';

import 'harness.dart';

const _phone = Size(390, 844);

Harness _twoAgents() {
  final h = Harness();
  h.host.handlers['list_roles'] = (_) => [
    {
      'id': 'coordinator',
      'name': '协调员',
      'description': '统筹',
      'model': {'default': 'fake/m', 'escalate': null},
      'budget_per_day_usd': null,
    },
    {
      'id': 'research',
      'name': '研究',
      'description': '研报',
      'model': {'default': 'fake/m', 'escalate': null},
      'budget_per_day_usd': null,
    },
  ];
  h.host.handlers['list_agents'] = (_) => [
    {'id': 'chief', 'role': 'coordinator', 'name': '小协'},
    {'id': 'alpha', 'role': 'research', 'name': '小研'},
  ];
  h.host.handlers['list_approvals'] = (_) => const <Object>[];
  return h;
}

void main() {
  test('lift 只拉竖向：横向位置不变，竖向离太阳的距离按倍数放大', () {
    const flat = OrbitGeometry(center: Offset(200, 400), minRx: 80, maxRx: 160);
    const tall = OrbitGeometry(center: Offset(200, 400), minRx: 80, maxRx: 160, lift: 3);
    expect(flat == tall, isFalse);
    for (final track in OrbitTrack.all) {
      for (final ecc in [0.3, 1.2, 2.5, 4.0]) {
        final a = OrbitPose.projectTrack(flat, track, ecc).position;
        final b = OrbitPose.projectTrack(tall, track, ecc).position;
        expect(b.dx, closeTo(a.dx, 1e-9));
        expect(b.dy - 400, closeTo((a.dy - 400) * 3, 1e-9));
      }
    }
  });

  test('竖屏外圈半宽：按给的窗宽比例算，不再被桌面的 220 下限撑出屏', () {
    final rx = OrbitPose.fitOuterRx(
      width: 390,
      topRoom: 300,
      bottomRoom: 300,
      lift: 3.6,
      widthFrac: 0.42,
      minOuter: 110,
    );
    expect(rx, lessThanOrEqualTo(390 * 0.42));
    expect(rx, greaterThanOrEqualTo(110));
  });

  group('手机竖屏', () {
    testWidgets('排布：底栏一行、待办在刘海和进度条下面、星球都在屏幕里、没有溢出', (tester) async {
      final h = _twoAgents();
      await h.savePaired();
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      await h.start(tester, size: _phone);

      expect(tester.takeException(), isNull);
      final footer = tester.getRect(find.byKey(const ValueKey('compact-footer')));
      expect(footer.left, 16);
      expect(footer.right, _phone.width - 16);
      expect(footer.bottom, _phone.height - 34 - 16);
      expect(find.byKey(const ValueKey('create-bot-bubble')), findsOneWidget);
      expect(find.byKey(const ValueKey('panel-bubble')), findsOneWidget);

      final inbox = find.byKey(const ValueKey('inbox-widget-compact')).evaluate().isNotEmpty
          ? find.byKey(const ValueKey('inbox-widget-compact'))
          : find.byKey(const ValueKey('inbox-widget-pill'));
      if (inbox.evaluate().isNotEmpty) {
        expect(tester.getRect(inbox).top, greaterThanOrEqualTo(47 + 48));
      }

      final sun = tester.getRect(find.byKey(const ValueKey('sun')));
      final planet = tester.getRect(find.byKey(const ValueKey('planet-alpha')));
      for (final r in [sun, planet]) {
        expect(r.center.dx, inInclusiveRange(0, _phone.width));
        expect(r.center.dy, inInclusiveRange(47 + 48, footer.top));
      }
      // 太阳收小了：比桌面上的直径 160 小得多。
      expect(sun.width * 0.46, lessThan(120));

      await h.stop(tester);
    });

    testWidgets('手指拖星球换轨：拖到内环松手就固定在内环', (tester) async {
      final h = _twoAgents();
      await h.savePaired();
      await h.start(tester, size: _phone);

      // 和 DesktopShell 手机排布同一套几何（没有刘海和横条）。
      const compactTop = 190.0;
      const compactBottom = 104.0;
      final center = Offset(_phone.width / 2, compactTop + (_phone.height - compactTop - compactBottom) * 0.5);
      final maxRx = OrbitPose.fitOuterRx(
        width: _phone.width,
        topRoom: center.dy - compactTop + 20,
        bottomRoom: _phone.height - center.dy - compactBottom - 10,
        lift: 3.6,
        widthFrac: 0.42,
        minOuter: 110,
      );
      final minRx = math.min(math.max(80.0 * 0.46 + 34, maxRx * OrbitTrack.all.first.frac), maxRx * 0.72);
      final orbit = OrbitGeometry(center: center, minRx: minRx, maxRx: maxRx, lift: 3.6);
      final innerTarget = OrbitPose.projectTrack(orbit, OrbitTrack.all[0], -math.pi / 2).position;

      final start = tester.getCenter(find.byKey(const ValueKey('planet-alpha')));
      final gesture = await tester.startGesture(start, kind: PointerDeviceKind.touch);
      await tester.pump();
      for (var step = 1; step <= 8; step++) {
        await gesture.moveTo(Offset.lerp(start, innerTarget, step / 8)!);
        await tester.pump(const Duration(milliseconds: 16));
      }
      await gesture.up();
      await tester.pumpAndSettle();
      expect(h.state.manualOrbitPins['alpha']?.trackId, 0);

      await h.stop(tester);
    });

    testWidgets('安卓侧滑返回逐层收起：左抽屉 → 底部详情 → 浮空窗；设置子页 → 设置目录 → 关闭', (tester) async {
      final h = _twoAgents();
      await h.savePaired();
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      await h.start(tester, size: _phone);

      // 1. 打开星球浮空窗，先打开左栏抽屉，验证系统返回只收起抽屉、不关浮空窗。
      await tester.tap(find.byKey(const ValueKey('planet-alpha')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-grabber')), findsOneWidget);
      expect(find.byKey(const ValueKey('sheet-compact-close')), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('sheet-menu')));
      await tester.pumpAndSettle();
      expect(tester.getRect(find.byKey(const ValueKey('sheet-drawer'))).left, greaterThanOrEqualTo(0));

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(tester.getRect(find.byKey(const ValueKey('sheet-drawer'))).left, lessThan(0));
      expect(find.byKey(const ValueKey('sheet-compact-close')), findsOneWidget);

      // 再打开底部员工详情：系统返回先收底部详情，再一次系统返回才收起浮空窗回到天穹。
      await tester.tap(find.byTooltip('展开员工详情'));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-scrim')), findsOneWidget);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-scrim')), findsNothing);
      expect(find.byKey(const ValueKey('sheet-compact-close')), findsOneWidget);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-compact-close')), findsNothing);
      expect(find.byKey(const ValueKey('compact-footer')), findsOneWidget);

      // 2. 打开设置并进“外观”子页：第一次返回退回设置目录，第二次返回关掉设置。
      await h.openSettings(tester, page: '外观');
      expect(find.byKey(const ValueKey('settings-back')), findsOneWidget);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('settings-back')), findsNothing);
      expect(find.byKey(const ValueKey('settings-nav')), findsOneWidget);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('settings-compact')), findsNothing);

      await h.stop(tester);
    });

    testWidgets('软键盘弹起：浮空窗抬到键盘上方并回收顶部留白，背后太阳位置不跳变', (tester) async {
      final h = _twoAgents();
      await h.savePaired();
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      await h.start(tester, size: _phone);

      await tester.tap(find.byKey(const ValueKey('planet-alpha')));
      await tester.pumpAndSettle();
      final sunBefore = tester.getCenter(find.byKey(const ValueKey('sun')));
      final sheetBefore = tester.getRect(find.byType(ClipRSuperellipse).first);

      // 模拟 320px 高的安卓软键盘弹起。
      tester.view.viewInsets = const FakeViewPadding(bottom: 320);
      await tester.pumpAndSettle();

      final sunAfter = tester.getCenter(find.byKey(const ValueKey('sun')));
      final sheetAfter = tester.getRect(find.byType(ClipRSuperellipse).first);
      expect(sunAfter, sunBefore);
      expect(sheetAfter.bottom, lessThanOrEqualTo(_phone.height - 320));
      // 键盘收走了底边，但面板顶边顺势上扩到安全区附近，仍保留充足聊天高度（> 450px）。
      expect(sheetAfter.height, greaterThan(450));
      expect(sheetAfter.top, lessThan(sheetBefore.top));

      await h.stop(tester);
    });
  });
}
