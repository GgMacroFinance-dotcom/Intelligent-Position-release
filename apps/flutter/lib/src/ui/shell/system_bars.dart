// 手机的系统栏（顶上的状态栏、底下的导航栏）：和 iOS 一样透明，界面铺到屏幕边上。
//
// Flutter 在安卓上默认给状态栏盖一层半透明灰，导航栏是实心的黑条或白条，iOS 上没有。
// 这里让两边一样：栏都透明，图标深浅跟着当前主题；外壳本来就用 SafeArea 和 MediaQuery 的内边距让开刘海和底部横条。

import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// 当前主题下系统栏的样子：浅色主题用深色图标，深色主题用浅色图标。
SystemUiOverlayStyle systemBarsFor(Brightness theme) {
  final icons = theme == Brightness.light ? Brightness.dark : Brightness.light;
  return SystemUiOverlayStyle(
    statusBarColor: const Color(0x00000000),
    // 安卓按“图标深浅”取，iOS 按“背景深浅”取，两个都给。
    statusBarIconBrightness: icons,
    statusBarBrightness: theme,
    systemNavigationBarColor: const Color(0x00000000),
    systemNavigationBarDividerColor: const Color(0x00000000),
    systemNavigationBarIconBrightness: icons,
    // 安卓 10 起系统会在透明导航栏后面自己补一层半透明底，关掉才是真透明。
    systemNavigationBarContrastEnforced: false,
    systemStatusBarContrastEnforced: false,
  );
}

/// 安卓：让界面画到系统栏下面。安卓 15 起系统本来就这样，更早的版本要自己开。
Future<void> enableEdgeToEdge() async {
  if (kIsWeb || !Platform.isAndroid) return;
  await SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
}

/// 把 [systemBarsFor] 挂到整棵界面上（放在 MaterialApp.builder 里，推进去的页面也算）。
class SystemBars extends StatelessWidget {
  const SystemBars({super.key, required this.brightness, required this.child});

  final Brightness brightness;
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      AnnotatedRegion<SystemUiOverlayStyle>(value: systemBarsFor(brightness), child: child);
}
