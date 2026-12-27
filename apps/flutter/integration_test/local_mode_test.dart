// “本机”模式在真的 App 里走一遍（docs/ip/desktop.md 第 9 节 C4 的完成条件）：
// 选“在这台电脑上用”、拉起内核子进程、对话一次、停掉以后没有残留；最后一个测试故意不停内核，
// 测试结束 App 被关掉，外面的脚本再看内核有没有跟着退（.github/workflows/flutter-desktop.yml）。
//
// 内核现在是假的（tool/fake_kernel.dart），等真的 `ip desktop`（C3）做好换成真的再跑：
//
//   dart compile exe tool/fake_kernel.dart -o /tmp/openip-kernel
//   OPENIP_KERNEL=/tmp/openip-kernel flutter test integration_test/local_mode_test.dart -d linux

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
import 'package:ip_app/src/ui/shell/cosmos.dart';

Future<void> pumpUntil(WidgetTester tester, bool Function() done, String what) async {
  final end = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail('等了 30 秒：$what');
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

  Future<(AppState, KernelSupervisor)> open(WidgetTester tester) async {
    final executable = bundledKernelPath();
    expect(executable, isNotNull, reason: '要用环境变量 OPENIP_KERNEL 指到内核');
    final home = await Directory.systemTemp.createTemp('openip');
    final kernel = KernelSupervisor(executable: executable!, home: home.path);
    // 不碰这台机器真的安全存储。
    final secrets = MemorySecretStore();
    final state = AppState(store: HostStore(secrets), prefs: secrets, kernel: kernel);
    await tester.pumpWidget(IpApp(state: state));
    await state.init();
    await pumpUntil(tester, () => find.byKey(const ValueKey('use-this-computer')).evaluate().isNotEmpty, '连接页');
    await tester.tap(find.byKey(const ValueKey('use-this-computer')));
    await pumpUntil(tester, () => state.status == ConnStatus.open && state.agents.isNotEmpty, '内核起来并连上');
    return (state, kernel);
  }

  testWidgets('启动、对话一次、停掉后没有残留', (tester) async {
    final (state, kernel) = await open(tester);
    expect(find.text('已连接 · 本机'), findsOneWidget);
    await state.send('你好');
    await pumpUntil(tester, () => state.messages.length == 2, '员工回复');
    expect((state.messages.last.body as TextBody).text, contains('你好'));

    final port = kernel.ready!.port;
    expect(await listening(port), isTrue);
    await state.stopKernel();
    expect(kernel.state, KernelState.stopped);
    expect(await listening(port), isFalse);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('App 没停内核就没了：内核自己退（由外面的脚本核对）', (tester) async {
    final (_, kernel) = await open(tester);
    expect(await listening(kernel.ready!.port), isTrue);
  });
}
