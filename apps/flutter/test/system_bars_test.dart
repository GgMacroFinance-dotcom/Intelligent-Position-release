// 手机的系统栏：和 iOS 一样透明，图标深浅跟着主题。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/settings.dart' show themeChoice;
import 'package:ip_app/src/ui/shell/system_bars.dart';
import 'package:ip_app/src/ui/skin/skin.dart';

import 'harness.dart';

void main() {
  test('两个栏都透明，安卓不补半透明底', () {
    for (final b in Brightness.values) {
      final s = systemBarsFor(b);
      expect(s.statusBarColor, const Color(0x00000000));
      expect(s.systemNavigationBarColor, const Color(0x00000000));
      expect(s.systemNavigationBarDividerColor, const Color(0x00000000));
      expect(s.systemNavigationBarContrastEnforced, isFalse);
      expect(s.systemStatusBarContrastEnforced, isFalse);
    }
  });

  test('浅色主题用深色图标，深色主题用浅色图标', () {
    final light = systemBarsFor(Brightness.light);
    expect(light.statusBarIconBrightness, Brightness.dark);
    expect(light.systemNavigationBarIconBrightness, Brightness.dark);
    expect(light.statusBarBrightness, Brightness.light);
    final dark = systemBarsFor(Brightness.dark);
    expect(dark.statusBarIconBrightness, Brightness.light);
    expect(dark.systemNavigationBarIconBrightness, Brightness.light);
    expect(dark.statusBarBrightness, Brightness.dark);
  });

  testWidgets('整个 App 挂着系统栏样式，换深色主题跟着换', (tester) async {
    addTearDown(() => themeChoice.value = ThemeMode.system);
    themeChoice.value = ThemeMode.light;
    final h = Harness();
    await h.savePaired();
    await h.start(tester);
    expect(find.byType(SystemBars), findsOneWidget);
    expect(tester.widget<SystemBars>(find.byType(SystemBars)).brightness, Brightness.light);
    themeChoice.value = ThemeMode.dark;
    await tester.pumpAndSettle();
    expect(tester.widget<SystemBars>(find.byType(SystemBars)).brightness, Brightness.dark);
    await h.stop(tester);
  });

  test('天穹和各皮肤按天空明度单独定顶栏、底栏图标深浅', () {
    // 天穹：顶部深群青用白字，底部浅蓝用深色横条。
    final cosmos = skySystemBarsFor(
      topSky: AppSkin.cosmos.palette.sky.first,
      bottomSky: AppSkin.cosmos.palette.sky.last,
    );
    expect(cosmos.statusBarIconBrightness, Brightness.light);
    expect(cosmos.systemNavigationBarIconBrightness, Brightness.dark);

    // 塔罗牌：顶底都是深色夜空，顶栏底栏都用浅色图标。
    final tarot = skySystemBarsFor(topSky: AppSkin.tarot.palette.sky.first, bottomSky: AppSkin.tarot.palette.sky.last);
    expect(tarot.statusBarIconBrightness, Brightness.light);
    expect(tarot.systemNavigationBarIconBrightness, Brightness.light);

    // 动漫皮肤：顶底都是浅色天空，深色模式下顶栏也保持深色图标。
    final anime = skySystemBarsFor(topSky: AppSkin.anime.palette.sky.first, bottomSky: AppSkin.anime.palette.sky.last);
    expect(anime.statusBarIconBrightness, Brightness.dark);
    expect(anime.systemNavigationBarIconBrightness, Brightness.dark);
  });

  testWidgets('首页挂着 SkySystemBars，换皮肤实时切换顶底明度', (tester) async {
    addTearDown(() => appSkin.value = AppSkin.cosmos);
    appSkin.value = AppSkin.cosmos;
    final h = Harness();
    await h.savePaired();
    await h.start(tester);
    expect(find.byType(SkySystemBars), findsOneWidget);
    final first = tester.widget<SkySystemBars>(find.byType(SkySystemBars));
    expect(first.topSky, AppSkin.cosmos.palette.sky.first);

    appSkin.value = AppSkin.anime;
    await tester.pumpAndSettle();
    final second = tester.widget<SkySystemBars>(find.byType(SkySystemBars));
    expect(second.topSky, AppSkin.anime.palette.sky.first);
    await h.stop(tester);
  });
}
