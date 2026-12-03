// 安卓手机上也用 iOS 的手感：主题的 platform 换成 iOS，滚动回弹、翻页能右滑返回、开关（Switch.adaptive）是 iOS 样式。

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/tokens.dart';

import 'harness.dart';

void main() {
  tearDown(() => iosFeelOnAndroid = false);

  test('只在安卓手机上换成 iOS，其他平台跟随系统', () {
    iosFeelOnAndroid = false;
    expect(themePlatform, isNull);
    expect(shellTheme(Brightness.light).platform, defaultTargetPlatform);
    iosFeelOnAndroid = true;
    for (final t in [shellTheme(Brightness.light), shellTheme(Brightness.dark), glassTheme()]) {
      expect(t.platform, TargetPlatform.iOS);
      // 字体还是安卓的排版，不去找安卓上没有的 iOS 字体名。
      expect(t.typography, Typography.material2021(platform: TargetPlatform.android));
    }
  });

  testWidgets('换成 iOS 以后：回弹滚动、iOS 翻页', (tester) async {
    iosFeelOnAndroid = true;
    late BuildContext ctx;
    await tester.pumpWidget(
      MaterialApp(
        theme: shellTheme(Brightness.light),
        home: Builder(
          builder: (context) {
            ctx = context;
            return Scaffold(body: ListView(children: [for (var i = 0; i < 50; i++) Text('第 $i 行')]));
          },
        ),
      ),
    );
    expect(ScrollConfiguration.of(ctx).getScrollPhysics(ctx), isA<BouncingScrollPhysics>());
    final transitions = Theme.of(ctx).pageTransitionsTheme.builders[TargetPlatform.iOS];
    expect(transitions, isA<CupertinoPageTransitionsBuilder>());
  });

  testWidgets('整个 App 在 iOS 手感下照常启动', (tester) async {
    iosFeelOnAndroid = true;
    final h = Harness();
    await h.savePaired();
    await h.start(tester);
    expect(Theme.of(tester.element(find.byType(Scaffold).first)).platform, TargetPlatform.iOS);
    await h.stop(tester);
  });
}
