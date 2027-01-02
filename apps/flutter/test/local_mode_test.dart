// “本机”模式的界面（docs/ip/desktop.md 第 4 节）：选本机、启动中、起不来、设置里的一组、托盘退出。
// 内核和主机都是假的；真的子进程在 kernel_test.dart 里测。

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/desktop/shell.dart';
import 'package:ip_app/src/protocol/wire.dart' show HostStatus;

import 'desktop_test.dart' show FakeTray, FakeWindow;
import 'harness.dart';

class FakeKernel extends KernelSupervisor {
  FakeKernel() : super(executable: '/ip', home: '/data');

  int starts = 0;
  int port = 50000;
  bool instant = false;
  Completer<void>? stopGate;

  void go(KernelState s, {KernelFailure? why}) {
    state = s;
    failure = why;
    ready = s == KernelState.running ? KernelReady(port: ++port, token: 'k$port', version: '9.9.9', protocol: 1) : null;
    notifyListeners();
  }

  @override
  Future<void> start() async {
    starts++;
    go(KernelState.starting);
    if (instant) go(KernelState.running);
  }

  @override
  Future<void> stop() async {
    go(KernelState.stopping);
    await stopGate?.future;
    go(KernelState.stopped);
  }
}

void main() {
  const desktop = Size(1280, 800);

  testWidgets('Windows 本机设置显示当前用量，断线清空，关掉设置停止取样', (tester) async {
    final h = Harness(kernel: FakeKernel()..instant = true);
    h.tools.sample = const HostStatus(
      atMs: 1,
      cpuPercent: 39,
      memUsedBytes: 3 << 30,
      memTotalBytes: 8 << 30,
      diskUsedBytes: 16 << 30,
      diskTotalBytes: 128 << 30,
    );
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    await h.start(tester, size: desktop);
    expect(h.tools.samples, 0);
    await h.openSettings(tester);
    expect(find.text('39%'), findsOneWidget);
    expect(find.text('3.0 / 8.0 GiB'), findsOneWidget);
    expect(find.text('16.0 / 128.0 GiB'), findsOneWidget);
    h.tools.sample = null;
    await tester.pump(const Duration(seconds: 15));
    await tester.pumpAndSettle();
    expect(h.tools.samples, 2);
    expect(find.text('39%'), findsNothing);
    expect(find.text('3.0 / 8.0 GiB'), findsNothing);
    await tester.tap(find.byTooltip('关闭'));
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 16));
    expect(h.tools.samples, 2);
    await h.stop(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));

  testWidgets('没带内核的安装包：连接页没有“在这台电脑上用”', (tester) async {
    final h = Harness();
    await h.start(tester, size: desktop);
    expect(find.text('连接主机'), findsOneWidget);
    expect(find.byKey(const ValueKey('use-this-computer')), findsNothing);
    await h.stop(tester);
  });

  testWidgets('选本机：启动中 → 主界面；崩了重启不离开主界面；彻底起不来时写原因、能重启', (tester) async {
    final kernel = FakeKernel();
    final h = Harness(kernel: kernel);
    await h.saveModel();
    await h.start(tester, size: desktop);
    await tester.tap(find.byKey(const ValueKey('use-this-computer')));
    await tester.pump();
    expect(kernel.starts, 1);
    expect(find.text('正在启动'), findsOneWidget);

    kernel.go(KernelState.running);
    await tester.pumpAndSettle();
    expect(find.text('已连接 · 本机'), findsOneWidget);
    final (uri, headers) = h.host.connects.last;
    expect('$uri', 'ws://127.0.0.1:${kernel.port}/ws');
    expect(headers['Authorization'], 'Bearer k${kernel.port}');

    // 自动重启：主界面留着，按新端口、新令牌重连。
    kernel.go(KernelState.starting);
    await tester.pump();
    expect(find.text('正在启动'), findsNothing);
    kernel.go(KernelState.running);
    await tester.pumpAndSettle();
    expect('${h.host.connects.last.$1}', 'ws://127.0.0.1:${kernel.port}/ws');
    expect(find.text('已连接 · 本机'), findsOneWidget);

    kernel.go(KernelState.failed, why: const KernelFailure('db_newer', '数据库版本比程序新', detail: '最后几行日志'));
    await tester.pumpAndSettle();
    expect(find.text('数据库版本比程序新'), findsOneWidget);
    expect(find.text('最后几行日志'), findsOneWidget);
    expect(find.text('打开日志'), findsOneWidget);
    await tester.tap(find.text('重启'));
    await tester.pump();
    expect(kernel.starts, 2);
    kernel.go(KernelState.running);
    await tester.pumpAndSettle();
    await h.stop(tester);
  });

  testWidgets('下次打开直接进本机；设置里看得到内核，没有“设备”页，能切回配对过的主机', (tester) async {
    final kernel = FakeKernel();
    final h = Harness(kernel: kernel);
    await h.savePaired();
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    // 启动中有个一直转的圈，pumpAndSettle 等不完，所以让内核一启动就就绪。
    kernel.instant = true;
    await h.start(tester, size: desktop);
    await tester.pumpAndSettle();
    expect('${h.host.connects.single.$1}', startsWith('ws://127.0.0.1:'));

    await h.openSettings(tester);
    expect(find.text('9.9.9'), findsOneWidget);
    expect(find.text('/data'), findsOneWidget);
    expect(find.text('定时任务'), findsWidgets);
    expect(find.text('设备'), findsNothing);
    await tester.ensureVisible(find.text('切换'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('切换'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('停下并切换'));
    await tester.pumpAndSettle();
    expect(kernel.state, KernelState.stopped);
    expect(h.secrets.values.containsKey('local.mode'), isFalse);
    expect('${h.host.connects.last.$1}', 'wss://ip.example.com/ws');
    await h.stop(tester);
  });

  testWidgets('托盘退出：窗口先藏起来，等内核停好才真的退', (tester) async {
    final kernel = FakeKernel()..stopGate = Completer<void>();
    final h = Harness(kernel: kernel);
    await h.saveModel();
    await h.start(tester, size: desktop);
    await h.state.useThisComputer();
    kernel.go(KernelState.running);
    await tester.pumpAndSettle();
    final tray = FakeTray();
    final window = FakeWindow();
    final shell = DesktopShell(state: h.state, tray: tray, window: window);
    await shell.init();

    tray.pick('quit');
    await tester.pump();
    expect(window.calls, ['hide']);
    expect(tray.disposed, isFalse);
    expect(tray.menu.single.enabled, isFalse);
    kernel.stopGate!.complete();
    await tester.pumpAndSettle();
    expect(kernel.state, KernelState.stopped);
    expect(window.calls, ['hide', 'quit']);
    expect(tray.disposed, isTrue);
    await h.stop(tester);
  });

  Future<(Harness, FakeKernel)> running(WidgetTester tester, {void Function(Harness h)? setUp}) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    setUp?.call(h);
    await h.start(tester, size: desktop);
    await tester.pumpAndSettle();
    return (h, kernel);
  }

  testWidgets('“审核”：每次点都新要一个地址，马上用系统浏览器打开；打不开时不把登录码写出来', (tester) async {
    var n = 0;
    final (h, _) = await running(
      tester,
      setUp: (h) =>
          h.host.handlers['open_context_review'] = (_) => {'url': 'http://127.0.0.1:50001/review#login=code${++n}'},
    );
    final opened = <String>[];
    var ok = true;
    h.state.openInBrowser = (uri) async {
      opened.add('$uri');
      return ok;
    };
    await h.openPanel(tester, '待办');
    final button = find.byKey(const ValueKey('context-review'));
    await tester.ensureVisible(button);
    await tester.tap(button);
    await tester.pumpAndSettle();
    ok = false;
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(opened, ['http://127.0.0.1:50001/review#login=code1', 'http://127.0.0.1:50001/review#login=code2']);
    expect(find.text('打不开审核页：系统没有打开浏览器'), findsOneWidget);
    expect(find.textContaining('code2'), findsNothing);
    await h.stop(tester);
  });

  testWidgets('连别的主机：没有“审核”按钮，也不提示价格', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester, size: desktop);
    await h.openPanel(tester, '待办');
    expect(find.byKey(const ValueKey('context-review')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('panel-section-roles')));
    await tester.pumpAndSettle();
    expect(find.textContaining('每日预算不生效'), findsNothing);
    await h.stop(tester);
  });

  testWidgets('岗位用的模型没登记价格：提示每日预算不生效；登记了就不提示', (tester) async {
    for (final priced in [false, true]) {
      final (h, _) = await running(
        tester,
        setUp: (h) => h.host.handlers['list_model_slots'] = (_) => [
          {
            'name': 'fake',
            'images': false,
            'models': [
              {
                'model': 'fake/m',
                'priced': priced,
                'roles': ['macro'],
                'agents': <Object>[],
              },
            ],
          },
        ],
      );
      await h.openPanel(tester, '岗位');
      expect(find.textContaining('每日预算不生效'), priced ? findsNothing : findsWidgets);
      await h.stop(tester);
    }
  });

  testWidgets('换模型的框和设置里都写明没有价格；Ollama 不提示', (tester) async {
    final (h, _) = await running(tester);
    await h.openSettings(tester);
    expect(find.textContaining('每日预算不生效'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('change-model')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('model-unpriced')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('provider-ollama')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('model-unpriced')), findsNothing);
    await h.stop(tester);
  });
}
