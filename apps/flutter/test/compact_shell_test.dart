// 手机竖屏上的天穹外壳：轨道竖向拉开、待办挪到进度条下面、底栏一行、让开刘海和底部横条。

import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/orbit.dart';
import 'package:ip_app/src/ui/shell/tokens.dart';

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
    setUp(() => Sizes.shellMin = 0);
    tearDown(() => Sizes.shellMin = 980);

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
  });
}
