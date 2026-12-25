// 手机竖屏上的天穹外壳：轨道竖向拉开、待办挪到进度条下面、底栏一行、让开刘海和底部横条。

import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/orbit.dart';

import 'harness.dart';

const _phone = Size(390, 844);
const _phoneLandscape = Size(852, 393);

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

  test('planeAngle 刚体旋转：保持桌面真 3D 远近纵深与距太阳距离不变，把水平外环斜置到左下 ↙ → 右上 ↗ 对角线', () {
    const flat = OrbitGeometry(center: Offset(200, 400), minRx: 120, maxRx: 240);
    const diag = OrbitGeometry(
      center: Offset(200, 400),
      minRx: 120,
      maxRx: 240,
      planeAngle: OrbitGeometry.compactPlaneAngle,
    );
    expect(flat == diag, isFalse);
    for (final track in OrbitTrack.all) {
      for (final ecc in [0.0, 0.8, 1.8, -math.pi / 2, math.pi / 2]) {
        final a = OrbitPose.projectTrack(flat, track, ecc);
        final b = OrbitPose.projectTrack(diag, track, ecc);
        // 刚体旋转严格保留 3D 纵深、透视近大远小、空气雾化以及距太阳中心的欧氏距离。
        expect(b.depth, closeTo(a.depth, 1e-9));
        expect(b.scale, closeTo(a.scale, 1e-9));
        expect(b.haze, closeTo(a.haze, 1e-9));
        expect((b.position - diag.center).distance, closeTo((a.position - flat.center).distance, 1e-9));
      }
    }
    // 右端点（-π/2）旋转到右上象限，左端点（+π/2）旋转到左下象限。
    final tipRight = OrbitPose.projectTrack(diag, OrbitTrack.all.last, -math.pi / 2).position;
    final tipLeft = OrbitPose.projectTrack(diag, OrbitTrack.all.last, math.pi / 2).position;
    expect(tipRight.dx, greaterThan(diag.center.dx));
    expect(tipRight.dy, lessThan(diag.center.dy));
    expect(tipLeft.dx, lessThan(diag.center.dx));
    expect(tipLeft.dy, greaterThan(diag.center.dy));
  });

  test('手机竖屏对角舞台几何：沿左下到右上吃满对角跨度、贴近屏边且不超出边界，同时保留 lift = 1.0 立体感', () {
    final orbit = OrbitGeometry.resolveStage(
      stageSize: _phone,
      compact: true,
      safePadding: const EdgeInsets.only(top: 47, bottom: 34),
      sunHomeScale: 0.46,
    );
    expect(orbit.lift, 1.0);
    expect(orbit.planeAngle, OrbitGeometry.compactPlaneAngle);
    // 沿对角线展开，外圈半长轴显著大于纯水平宽度的一半（195px）。
    expect(orbit.maxRx, greaterThan(220.0));
    for (var i = 0; i < 64; i++) {
      final p = OrbitPose.projectTrack(orbit, OrbitTrack.all.last, (i / 64) * math.pi * 2).position;
      expect(p.dx, inInclusiveRange(8.0, _phone.width - 8.0));
      expect(p.dy, inInclusiveRange(47.0 + 96.0, _phone.height - 34.0 - 96.0));
    }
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

      // 与 DesktopShell 共用 OrbitGeometry.resolveStage 单一真源（不再手动复制公式）。
      final orbit = OrbitGeometry.resolveStage(stageSize: _phone, compact: true, sunHomeScale: 0.46);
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

  test('手机横屏舞台几何：切回桌面水平 3D 三环（planeAngle = 0°），避让四向安全区并吃满横屏宽画幅', () {
    const safe = EdgeInsets.only(left: 59, right: 59, bottom: 21);
    final sunScale = OrbitGeometry.sunScaleFor(stageSize: _phoneLandscape, compact: false);
    final planetScale = OrbitGeometry.planetScaleFor(stageSize: _phoneLandscape, compact: false);
    expect(sunScale, inInclusiveRange(0.50, 0.65));
    expect(planetScale, inInclusiveRange(0.70, 0.85));
    expect(OrbitGeometry.sunScaleFor(stageSize: const Size(1280, 800), compact: false), 1.0);
    expect(OrbitGeometry.planetScaleFor(stageSize: const Size(1280, 800), compact: false), 1.0);

    final orbit = OrbitGeometry.resolveStage(stageSize: _phoneLandscape, compact: false, safePadding: safe);
    expect(orbit.lift, 1.0);
    expect(orbit.planeAngle, 0.0);
    // 吃满横屏宽画幅，外圈半长轴显著拉开。
    expect(orbit.maxRx, greaterThan(280.0));
    for (var i = 0; i < 64; i++) {
      final p = OrbitPose.projectTrack(orbit, OrbitTrack.all.last, (i / 64) * math.pi * 2).position;
      expect(p.dx, inInclusiveRange(safe.left, _phoneLandscape.width - safe.right));
      expect(p.dy, inInclusiveRange(48.0, _phoneLandscape.height - safe.bottom - 48.0));
    }
  });

  group('手机横屏（桌面同构微缩态）', () {
    testWidgets('排布与交互：切桌面水平三环、避让灵动岛与底条、可拖轨，工作窗常驻双栏且右详情侧滑覆盖', (tester) async {
      final h = _twoAgents();
      await h.savePaired();
      tester.view.padding = const FakeViewPadding(left: 59, right: 59, bottom: 21);
      await h.start(tester, size: _phoneLandscape);

      expect(tester.takeException(), isNull);
      // 横屏切回桌面顶底栏骨架（不再走竖屏 compact-footer），且左右底严格避开灵动岛与底部横条。
      expect(find.byKey(const ValueKey('compact-footer')), findsNothing);
      final panelRect = tester.getRect(find.byKey(const ValueKey('panel-bubble')));
      expect(panelRect.right, lessThanOrEqualTo(_phoneLandscape.width - 59));
      expect(panelRect.bottom, lessThanOrEqualTo(_phoneLandscape.height - 21));

      final sunRect = tester.getRect(find.byKey(const ValueKey('sun')));
      final planetRect = tester.getRect(find.byKey(const ValueKey('planet-alpha')));
      for (final r in [sunRect, planetRect]) {
        expect(r.center.dx, inInclusiveRange(59, _phoneLandscape.width - 59));
        expect(r.center.dy, inInclusiveRange(36, panelRect.top));
      }

      // 横屏下同样支持手指把星球拖进内环并持久化到状态。
      const safe = EdgeInsets.only(left: 59, right: 59, bottom: 21);
      final orbit = OrbitGeometry.resolveStage(stageSize: _phoneLandscape, compact: false, safePadding: safe);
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

      // 点开星球工作窗：常驻桌面「左栏 + 中聊天」，不再出现竖屏抽屉按钮；左右避开灵动岛，顶星条收薄给聊天让高。
      await tester.tap(find.byKey(const ValueKey('planet-alpha')));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey('sheet-menu')), findsNothing);
      final sheetRect = tester.getRect(find.byType(ClipRSuperellipse).first);
      expect(sheetRect.left, greaterThanOrEqualTo(59));
      expect(sheetRect.right, lessThanOrEqualTo(_phoneLandscape.width - 59));
      expect(sheetRect.top, lessThanOrEqualTo(72));
      expect(sheetRect.height, greaterThan(280));

      // 打开右侧详情：在窄横屏宽度下走右侧浮层（带遮罩），系统返回先关详情再关工作窗。
      await tester.tap(find.byTooltip('展开员工详情'));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-detail-scrim')), findsOneWidget);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-detail-scrim')), findsNothing);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('panel-bubble')), findsOneWidget);

      // 矮横屏里打开设置也不溢出。
      await h.openSettings(tester);
      expect(tester.takeException(), isNull);

      await h.stop(tester);
    });

    testWidgets('竖屏 ↔ 横屏连续旋转：轨道固定与打开中的工作窗状态不丢失、无溢出', (tester) async {
      final h = _twoAgents();
      await h.savePaired();
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      await h.start(tester, size: _phone);

      await tester.tap(find.byKey(const ValueKey('planet-alpha')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('sheet-menu')), findsOneWidget);

      // 旋转到横屏：切为桌面常驻双栏，不丢当前员工面板。
      tester.view.padding = const FakeViewPadding(left: 59, right: 59, bottom: 21);
      tester.view.physicalSize = _phoneLandscape;
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey('sheet-menu')), findsNothing);

      // 再旋回竖屏：恢复竖屏抽屉模式且无报错。
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      tester.view.physicalSize = _phone;
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey('sheet-menu')), findsOneWidget);

      await h.stop(tester);
    });
  });
}
