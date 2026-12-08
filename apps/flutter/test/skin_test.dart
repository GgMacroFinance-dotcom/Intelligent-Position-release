// 主题皮肤（lib/src/ui/skin/）：设置里能换、存到本机、下次启动读回来；换了以后配色和星球跟着换。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/celestial_body.dart';
import 'package:ip_app/src/ui/shell/tokens.dart';
import 'package:ip_app/src/ui/skin/skin.dart';
import 'package:ip_app/src/ui/skin/skin_art.dart';

import 'harness.dart';

void main() {
  tearDown(() {
    debugEnableAllSkins = false;
    appSkin.value = AppSkin.cosmos;
  });

  testWidgets('正式版默认只上线天穹：外观页不露出其余 5 套试做皮肤，旧存档自动回退天穹', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.secrets.write('ui.skin', 'robots');
    await loadSkin(h.secrets);
    expect(appSkin.value, AppSkin.cosmos);

    await h.start(tester, size: const Size(1280, 800));
    await tester.tap(find.byTooltip('我'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('外观'));
    await tester.pumpAndSettle();

    expect(find.text('主题皮肤'), findsNothing);
    expect(find.byKey(const ValueKey('skin-robots')), findsNothing);
    await h.stop(tester);
  });

  testWidgets('打开试做皮肤开关时：设置“外观”里选一套皮肤存到本机，换回天穹也行', (tester) async {
    debugEnableAllSkins = true;
    final h = Harness();
    await h.savePaired();
    await loadSkin(h.secrets);
    await h.start(tester, size: const Size(1280, 800));
    expect(find.byType(SkinBackdrop), findsNothing);

    await tester.tap(find.byTooltip('我'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('外观'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byKey(const ValueKey('skin-robots')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('skin-robots')));
    await tester.pumpAndSettle();

    expect(appSkin.value, AppSkin.robots);
    expect(h.secrets.values['ui.skin'], 'robots');
    expect(find.byType(SkinBackdrop), findsOneWidget);
    // 太阳（幕僚长）画的是皮肤的形象。
    final sun = find.descendant(of: find.byType(CelestialBody), matching: find.byType(CustomPaint));
    expect(tester.widgetList<CustomPaint>(sun).any((p) => p.painter is SkinFigurePainter), isTrue);
    // 界面配色也换了。
    final ctx = tester.element(find.byType(SkinBackdrop));
    expect(Shell.of(ctx).accent, shellFor(AppSkin.robots, Theme.of(ctx).brightness).accent);

    await tester.ensureVisible(find.byKey(const ValueKey('skin-cosmos')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('skin-cosmos')));
    await tester.pumpAndSettle();
    expect(find.byType(SkinBackdrop), findsNothing);
    expect(h.secrets.values['ui.skin'], 'cosmos');

    await h.stop(tester);
  });

  test('打开试做皮肤开关时启动读回上次的皮肤；存的值不认识就留在天穹', () async {
    debugEnableAllSkins = true;
    final h = Harness();
    await h.secrets.write('ui.skin', 'tarot');
    await loadSkin(h.secrets);
    expect(appSkin.value, AppSkin.tarot);

    appSkin.value = AppSkin.cosmos;
    await h.secrets.write('ui.skin', 'nope');
    await loadSkin(h.secrets);
    expect(appSkin.value, AppSkin.cosmos);
  });

  test('每套皮肤浅色、深色、玻璃窗都有配色，字和底的对比够', () {
    double contrast(Color a, Color b) {
      final la = a.computeLuminance(), lb = b.computeLuminance();
      return (_max(la, lb) + 0.05) / (_min(la, lb) + 0.05);
    }

    for (final skin in AppSkin.values) {
      for (final b in Brightness.values) {
        final s = shellFor(skin, b);
        expect(contrast(s.ink, s.app), greaterThan(7), reason: '${skin.code} $b');
      }
      final g = glassFor(skin);
      expect(contrast(g.ink, g.app), greaterThan(7), reason: '${skin.code} glass');
    }
  });

  testWidgets('每套皮肤的十个形象和背景都画得出来，不抛错', (tester) async {
    for (final skin in AppSkin.values) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Stack(
            children: [
              SkinBackdrop(skin: skin),
              for (var v = 0; v < 10; v++)
                Positioned(
                  left: v * 60.0,
                  top: 10,
                  child: CustomPaint(
                    size: const Size(56, 56),
                    painter: SkinFigurePainter(skin: skin, variant: v, radius: 24, seed: v / 10),
                  ),
                ),
            ],
          ),
        ),
      );
      expect(tester.takeException(), isNull, reason: skin.code);
    }
  });
}

double _max(double a, double b) => a > b ? a : b;
double _min(double a, double b) => a < b ? a : b;
