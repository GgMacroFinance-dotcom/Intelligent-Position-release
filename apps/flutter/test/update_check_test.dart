// 查新版：从 Release 列表里挑对版本，设置里点了才查。GitHub 是假的。

import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/desktop/update_check.dart';
import 'package:ip_app/src/product.dart';
import 'package:ip_app/src/ui/shell/settings.dart';

Map<String, Object?> release(String tag, {bool draft = false, bool pre = false}) => {
  'tag_name': tag,
  'draft': draft,
  'prerelease': pre,
};

void main() {
  test('挑版本最高的正式版，按数字比', () {
    final list = [
      release('v9.0.0'),
      // 另一个产品的，不能混。
      release(kPersonal ? 'app-v9.0.0' : 'desktop-v9.0.0'),
      release('${kReleaseTag}2.0.0', draft: true),
      release('${kReleaseTag}1.9.0-beta', pre: true),
      release('${kReleaseTag}1.8.0', pre: true),
      release('${kReleaseTag}0.9.2'),
      release('${kReleaseTag}0.10.0'),
      release('${kReleaseTag}0.9.0'),
    ];
    final found = newerRelease(list, '0.9.0');
    expect(found?.version, '0.10.0');
    expect(found?.url, endsWith('/releases/tag/${kReleaseTag}0.10.0'));
    expect(newerRelease(list, '0.10.0'), isNull);
    expect(newerRelease(list, '1.0.0'), isNull);
    expect(newerRelease(const <Object?>[], '0.9.0'), isNull);
    expect(() => newerRelease({'message': 'rate limited'}, '0.9.0'), throwsFormatException);
  });

  test('请求：读列表；不是 200 就报错', () async {
    // 界面测试的环境会把 HTTP 请求都换成假的 400，这条要真连本机的假服务。
    final overrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() => HttpOverrides.global = overrides);
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    var status = 200;
    server.listen((req) {
      req.response
        ..statusCode = status
        ..write(jsonEncode([release('${kReleaseTag}0.9.1')]))
        ..close();
    });
    final api = Uri.parse('http://127.0.0.1:${server.port}/releases');
    expect((await checkForUpdate(current: '0.9.0', api: api))?.version, '0.9.1');
    status = 403;
    await expectLater(checkForUpdate(current: '0.9.0', api: api), throwsA(isA<HttpException>()));
  });

  testWidgets('点了才查；有新版给下载，查不到能再试', (tester) async {
    var calls = 0;
    final answers = <Future<NewRelease?> Function()>[
      () async => throw const SocketException('断网'),
      () async => null,
      () async => const NewRelease('1.0.0'),
    ];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: UpdateRow(check: () => answers[calls++]())),
      ),
    );
    expect(calls, 0);
    await tester.tap(find.text('检查'));
    await tester.pumpAndSettle();
    expect(find.textContaining('没查到'), findsOneWidget);
    await tester.tap(find.text('检查'));
    await tester.pumpAndSettle();
    expect(find.text('已经是最新版'), findsOneWidget);
    await tester.tap(find.text('检查'));
    await tester.pumpAndSettle();
    expect(find.text('有新版 1.0.0'), findsOneWidget);
    expect(find.text('去下载'), findsOneWidget);
    expect(calls, 3);
  });
}
