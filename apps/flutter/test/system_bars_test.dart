// 手机的系统栏：和 iOS 一样透明，图标深浅跟着主题。

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/settings.dart' show themeChoice;
import 'package:ip_app/src/ui/shell/system_bars.dart';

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
}
