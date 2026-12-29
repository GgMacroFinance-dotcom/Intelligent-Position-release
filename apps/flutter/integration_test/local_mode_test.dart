// “本机”模式在真的 App 里走一遍（docs/ip/desktop.md 第 9 节 C4 的完成条件）：
// 选“在这台电脑上用”、走完引导（C5：填模型、真的发请求试一下、跳过导入）、拉起内核子进程、对话一次、停掉以后没有残留；最后一个测试故意不停内核，
// 测试结束 App 被关掉，外面的脚本再看内核有没有跟着退（.github/workflows/flutter-desktop.yml）。
//
// 模型服务是这个测试里起的假 HTTP 服务，不调真模型。没导入时的空状态用假内核的 empty 模式另走一遍。
// 内核现在是假的（tool/fake_kernel.dart），等真的 `ip desktop`（C3）做好换成真的再跑：
//
//   dart compile exe -DIP_VERSION=$(tool/package/version.sh) tool/fake_kernel.dart -o /tmp/openip-kernel
//   OPENIP_KERNEL=/tmp/openip-kernel tool/personal.sh test integration_test/local_mode_test.dart -d linux

import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:ip_app/main.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/protocol/client.dart';
import 'package:ip_app/src/protocol/models.dart';
import 'package:ip_app/src/storage.dart';
import 'package:ip_app/src/ui/import_pack.dart';
import 'package:ip_app/src/ui/shell/cosmos.dart';

Future<void> pumpUntil(
  WidgetTester tester,
  bool Function() done,
  String what, {
  Duration limit = const Duration(seconds: 30),
}) async {
  final end = DateTime.now().add(limit);
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail('等了 ${limit.inSeconds} 秒：$what');
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<bool> listening(int port) async {
  try {
    (await Socket.connect(InternetAddress.loopbackIPv4, port)).destroy();
    return true;
  } on SocketException {
    return false;
  }
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  CosmosBackdrop.animate = false;

  late HttpServer models;
  final keysSeen = <String?>[];
  setUpAll(() async {
    models = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    models.listen((req) async {
      keysSeen.add(req.headers.value('authorization'));
      await req.drain<void>();
      req.response.write(jsonEncode({'choices': <Object>[]}));
      await req.response.close();
    });
  });
  tearDownAll(() => models.close(force: true));

  Finder k(String key) => find.byKey(ValueKey(key));

  Future<void> tap(WidgetTester tester, Finder f) async {
    await tester.ensureVisible(f);
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(f);
    await tester.pump(const Duration(milliseconds: 100));
  }

  /// 存一张截图（环境变量 OPENIP_SHOTS 指到目录，只在 Linux X11 上有用，要装 ImageMagick）。
  Future<void> shot(WidgetTester tester, String name) async {
    final dir = Platform.environment['OPENIP_SHOTS'];
    if (dir == null) return;
    for (var i = 0; i < 12; i++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
    await Process.run('import', ['-window', 'root', '$dir/$name.png']);
  }

  Future<(AppState, KernelSupervisor)> open(WidgetTester tester, {String mode = ''}) async {
    final executable = bundledKernelPath();
    expect(executable, isNotNull, reason: '要用环境变量 OPENIP_KERNEL 指到内核');
    final home = await Directory.systemTemp.createTemp('openip');
    // 不碰这台机器真的安全存储。
    final secrets = MemorySecretStore();
    final keys = ModelKeyStore(secrets);
    final kernel = KernelSupervisor(
      executable: executable!,
      home: home.path,
      environment: () async => {...await keys.load(), 'FAKE_KERNEL': mode},
    );
    final state = AppState(store: HostStore(secrets), prefs: secrets, kernel: kernel, modelKeys: keys);
    await tester.pumpWidget(IpApp(state: state));
    await state.init();
    await pumpUntil(tester, () => find.byKey(const ValueKey('use-this-computer')).evaluate().isNotEmpty, '连接页');
    await tap(tester, k('use-this-computer'));

    // 第 1 步：填模型，“下一步”先真的发一次请求。
    await pumpUntil(tester, () => k('model-save').evaluate().isNotEmpty, '选模型那一步');
    await shot(tester, '1-model');
    await tap(tester, k('provider-custom'));
    await tester.enterText(k('model-url'), 'http://127.0.0.1:${models.port}/v1');
    await tester.enterText(k('model-key'), 'sk-test');
    await tester.enterText(k('model-name'), 'fake-model');
    await tap(tester, k('model-save'));
    // 第 2 步：先跳过导入。
    await pumpUntil(tester, () => k('onboarding-skip-import').evaluate().isNotEmpty, '导入那一步');
    expect(keysSeen.last, 'Bearer sk-test');
    await shot(tester, '2-import');
    await tap(tester, k('onboarding-skip-import'));
    await pumpUntil(
      tester,
      () => state.status == ConnStatus.open && (state.agents.isNotEmpty || state.noStaff),
      '内核起来并连上',
    );
    return (state, kernel);
  }

  testWidgets('启动、对话一次、停掉后没有残留', (tester) async {
    final (state, kernel) = await open(tester);
    // 选的模型经环境变量到了内核。
    expect(state.roles.single.model, 'custom/fake-model');
    // 第 3 步：有协调员，直接是和它的对话，写了就能发。
    await pumpUntil(tester, () => k('welcome').evaluate().isNotEmpty, '欢迎消息');
    await shot(tester, '3-welcome');
    await tester.enterText(find.byType(TextField).last, '你好');
    await tester.pump(const Duration(milliseconds: 100));
    await tap(tester, find.byIcon(Icons.arrow_upward).last);
    await pumpUntil(tester, () => state.messages.length == 2, '员工回复');
    expect((state.messages.last.body as TextBody).text, contains('你好'));

    final port = kernel.ready!.port;
    expect(await listening(port), isTrue);
    await state.stopKernel();
    expect(kernel.state, KernelState.stopped);
    expect(await listening(port), isFalse);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('没导入 I.P. 包：首页指到导入，自己也能新建岗位', (tester) async {
    final (state, _) = await open(tester, mode: 'empty');
    await pumpUntil(tester, () => k('no-staff-home').evaluate().isNotEmpty, '空状态');
    expect(find.text('已连接 · 本机'), findsOneWidget);
    await shot(tester, '4-empty');
    await tap(tester, k('import-pack'));
    await pumpUntil(tester, () => find.byType(ImportPanel).evaluate().isNotEmpty, '导入框');
    await tap(tester, find.text('关闭'));
    await pumpUntil(tester, () => find.byType(ImportPanel).evaluate().isEmpty, '导入框关掉');
    await tap(tester, k('panel-bubble'));
    await tap(tester, k('panel-section-chat'));
    await shot(tester, '5-empty-chat');
    await tester.tapAt(const Offset(20, 4));
    await tester.pump(const Duration(milliseconds: 500));

    await tap(tester, k('create-first-role'));
    await pumpUntil(tester, () => k('create-bot-name-input').evaluate().isNotEmpty, '新建框');
    await tester.enterText(k('create-bot-name-input'), '小助');
    await tester.pump(const Duration(milliseconds: 300));
    await shot(tester, '6-create');
    await tap(tester, k('create-bot-submit'));
    await pumpUntil(tester, () => state.agents.isNotEmpty, '员工建在内核里');
    expect(state.roles.single.model, 'custom/fake-model');
    expect(state.noStaff, isFalse);
    await state.stopKernel();
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('App 没停内核就没了：内核自己退（由外面的脚本核对）', (tester) async {
    final (_, kernel) = await open(tester);
    expect(await listening(kernel.ready!.port), isTrue);
  });
}
