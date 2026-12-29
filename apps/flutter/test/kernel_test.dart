// “本机”模式的内核子进程（docs/ip/desktop.md 4.1）：拉起、握手、看护、退出。
// 用真的子进程跑假内核（tool/fake_kernel.dart），不是真的 `ip desktop`。

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/desktop/model_setup.dart';
import 'package:ip_app/src/protocol/client.dart';
import 'package:ip_app/src/protocol/models.dart';
import 'package:ip_app/src/product.dart';
import 'package:ip_app/src/storage.dart';

final _dart = [
  Platform.environment['FLUTTER_ROOT']!,
  'bin',
  'cache',
  'dart-sdk',
  'bin',
  Platform.isWindows ? 'dart.exe' : 'dart',
].join(Platform.pathSeparator);

Future<void> until(bool Function() done, String what) async {
  final end = DateTime.now().add(const Duration(seconds: 20));
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail('等了 20 秒：$what');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

/// 端口还有没有人听：用来确认内核真的退了。
Future<bool> listening(int port) async {
  try {
    (await Socket.connect(InternetAddress.loopbackIPv4, port)).destroy();
    return true;
  } on SocketException {
    return false;
  }
}

void main() {
  late Directory home;
  setUp(() async => home = await Directory.systemTemp.createTemp('kernel'));
  tearDown(() => home.delete(recursive: true));

  KernelSupervisor kernel(String mode, {Duration? startTimeout, Duration? stopTimeout, ModelKeyStore? keys}) {
    final k = KernelSupervisor(
      executable: _dart,
      arguments: ['-DIP_VERSION=$kAppVersion', 'tool/fake_kernel.dart'],
      home: home.path,
      environment: () async => {...?await keys?.load(), 'FAKE_KERNEL': mode},
      startTimeout: startTimeout ?? const Duration(seconds: 20),
      stopTimeout: stopTimeout ?? const Duration(seconds: 20),
    );
    addTearDown(k.stop);
    return k;
  }

  test('起来、停下：令牌和端口读得到，停完端口没人听', () async {
    final k = kernel('');
    final states = <KernelState>[];
    k.addListener(() => states.add(k.state));
    await k.start();
    await until(() => k.state == KernelState.running, '内核就绪');
    final ready = k.ready!;
    expect(ready.token, hasLength(64));
    expect(await listening(ready.port), isTrue);
    await k.stop();
    expect(k.state, KernelState.stopped);
    expect(await listening(ready.port), isFalse);
    expect(states, [KernelState.starting, KernelState.running, KernelState.stopping, KernelState.stopped]);

    // 重启换端口、换令牌。
    await k.start();
    await until(() => k.state == KernelState.running, '再次就绪');
    await k.restart();
    await until(() => k.state == KernelState.running, '重启后就绪');
    expect(k.ready!.token, isNot(ready.token));
  });

  test('正在启动时叫停、紧接着又启动：只剩一个，锁不打架', () async {
    final k = kernel('');
    final first = k.start();
    final stopped = k.stop();
    final again = k.start();
    await Future.wait([first, stopped, again]);
    await until(() => k.state == KernelState.running || k.state == KernelState.failed, '就绪');
    expect(k.state, KernelState.running, reason: k.failure?.message);
    await k.stop();
    expect(k.state, KernelState.stopped);
  });

  test('内核说起不来：显示它给的代码和话，不自动重启', () async {
    final k = kernel('error');
    await k.start();
    await until(() => k.state == KernelState.failed, '失败');
    expect(k.failure!.code, 'model_key_missing');
    expect(k.failure!.message, '没有模型 key');
  });

  test('数据目录被别的内核占着', () async {
    final a = kernel('');
    await a.start();
    await until(() => a.state == KernelState.running, '第一个就绪');
    final b = kernel('');
    await b.start();
    await until(() => b.state == KernelState.failed, '第二个失败');
    expect(b.failure!.code, 'home_locked');
    expect(a.state, KernelState.running);
  });

  test('就绪那一行看不懂、协议或程序的版本不一样、一直不说话：都算失败，并且关掉那个进程', () async {
    final garbage = kernel('garbage');
    await garbage.start();
    await until(() => garbage.state == KernelState.failed, '看不懂');
    expect(garbage.failure!.code, KernelFailure.handshake);
    await garbage.stop();

    final other = kernel('protocol');
    await other.start();
    await until(() => other.state == KernelState.failed, '协议不一样');
    expect(other.failure!.code, KernelFailure.protocol);
    await other.stop();

    final older = kernel('version');
    await older.start();
    await until(() => older.state == KernelState.failed, '版本不一样');
    expect(older.failure!.code, KernelFailure.version);
    await older.stop();

    final silent = kernel('silent', startTimeout: const Duration(seconds: 2));
    await silent.start();
    await until(() => silent.state == KernelState.failed, '不说话');
    expect(silent.failure!.code, KernelFailure.handshake);
    expect(silent.failure!.detail, contains('假内核启动'));
    await silent.stop();

    // 几个都退干净了，数据目录的锁能再拿到。
    final ok = kernel('');
    await ok.start();
    await until(() => ok.state == KernelState.running || ok.state == KernelState.failed, '再起一个');
    expect(ok.state, KernelState.running, reason: ok.failure?.message);
  });

  test('程序不存在', () async {
    final k = KernelSupervisor(executable: '${home.path}/没有', home: home.path);
    await k.start();
    expect(k.state, KernelState.failed);
    expect(k.failure!.code, KernelFailure.spawn);
  });

  test('崩一次自动重启；一分钟内再崩就停下', () async {
    final once = kernel('crash_once');
    await once.start();
    await until(() => once.state == KernelState.running, '就绪');
    final first = once.ready!.token;
    await until(() => once.state == KernelState.running && once.ready!.token != first, '自动重启');
    await once.stop();

    final always = kernel('crash');
    var starts = 0;
    always.addListener(() => starts += always.state == KernelState.starting ? 1 : 0);
    await always.start();
    await until(() => always.state == KernelState.failed, '停下');
    expect(starts, 2);
    expect(always.failure!.code, KernelFailure.crashed);
    expect(always.failure!.message, contains('3'));
    expect(always.failure!.detail, contains('假装崩溃'));
  });

  test('关了标准输入还不退：到时间强杀', () async {
    final k = kernel('stubborn', stopTimeout: const Duration(seconds: 1));
    await k.start();
    await until(() => k.state == KernelState.running, '就绪');
    final port = k.ready!.port;
    await k.stop();
    expect(k.state, KernelState.stopped);
    expect(await listening(port), isFalse);
  });

  test('整条路：选“在这台电脑上用”、对话一次、内核重启后接着用、切走后没有残留', () async {
    final secrets = MemorySecretStore();
    final keys = ModelKeyStore(secrets);
    final k = kernel('', keys: keys);
    final state = AppState(store: HostStore(secrets), prefs: secrets, kernel: k, modelKeys: keys);
    await state.init();
    expect(state.host, isNull);
    await state.useThisComputer();
    expect(state.onboarding, OnboardingStep.model);
    await state.useModel(ModelSetup.parse(modelProviders.first, model: 'glm-5.4', key: 'sk-1'));
    await until(() => state.agents.isNotEmpty, '连上并拉到员工');
    expect(state.localMode, isTrue);
    expect(state.roles.single.model, 'glm/glm-5.4', reason: '选的模型经环境变量到了内核');
    expect(state.hostLabel, '本机');
    await state.send('你好');
    await until(() => state.messages.length == 2, '员工回复');
    expect((state.messages.last.body as TextBody).text, '收到：你好');

    final port = k.ready!.port;
    await k.restart();
    await until(() => state.status == ConnStatus.open && k.ready?.port != port, '重启后重新连上');

    // 令牌和端口只在内存里。
    expect(secrets.values.keys, unorderedEquals(['local.mode', 'local.model_env']));
    final last = k.ready!.port;
    await state.leaveThisComputer();
    expect(state.localMode, isFalse);
    expect(state.host, isNull);
    expect(k.state, KernelState.stopped);
    expect(await listening(last), isFalse);
    // 模型 key 留着，切回来不用重填。
    expect(secrets.values.keys, ['local.model_env']);
    state.dispose();
  });

  test('数据目录和模型 key', () async {
    expect(kernelHome(os: 'windows', environment: {'LOCALAPPDATA': r'C:\u\Local'}), 'C:\\u\\Local\\$kProductFileName');
    expect(
      kernelHome(os: 'macos', environment: {'HOME': '/Users/u'}),
      '/Users/u/Library/Application Support/$kProductFileName',
    );
    expect(
      kernelHome(os: 'linux', environment: {'HOME': '/home/u'}),
      '/home/u/.local/share/${kProductFileName.toLowerCase()}',
    );
    expect(
      kernelHome(os: 'linux', environment: {'HOME': '/home/u', 'XDG_DATA_HOME': '/d'}),
      '/d/${kProductFileName.toLowerCase()}',
    );
    expect(kernelHome(os: 'linux', environment: {}), isNull);

    final keys = ModelKeyStore(MemorySecretStore());
    expect(await keys.load(), isEmpty);
    await keys.save({'GLM_API_KEY': 'k'});
    expect(await keys.load(), {'GLM_API_KEY': 'k'});
  });
}
