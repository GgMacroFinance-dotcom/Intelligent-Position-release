// 第一次在这台电脑上用（docs/ip/desktop.md 第 7 节）：引导页、存 key、导入入口、还没有员工时的空状态。
// 内核、主机、服务商都是假的；“试一下”真的发请求那一段在 model_setup_test.dart。

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/desktop/model_setup.dart';
import 'package:ip_app/src/host.dart';
import 'package:ip_app/src/storage.dart';
import 'package:ip_app/src/ui/import_pack.dart';

import 'harness.dart';
import 'local_mode_test.dart' show FakeKernel;

/// 没有 Secret Service 的 Linux 桌面：读写都报错。
class BrokenStore implements SecretStore {
  @override
  Future<String?> read(String key) => throw StateError('没有 Secret Service');
  @override
  Future<void> write(String key, String value) => throw StateError('没有 Secret Service');
  @override
  Future<void> delete(String key) => throw StateError('没有 Secret Service');
}

/// 锁着的钥匙串：读写都报错，解开以后和平常一样。
class LockedStore extends MemorySecretStore {
  bool locked = true;

  @override
  Future<String?> read(String key) => locked ? throw StateError('Libsecret error') : super.read(key);
}

Finder k(String key) => find.byKey(ValueKey(key));

Future<void> tap(WidgetTester tester, Finder f) async {
  await tester.ensureVisible(f);
  await tester.tap(f);
  await tester.pumpAndSettle();
}

void main() {
  const desktop = Size(1280, 800);

  /// 内核里还没有岗位和员工。
  void emptyOrg(Harness h) {
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    for (final t in ['list_roles', 'list_agents', 'list_threads', 'list_approvals', 'list_tasks', 'list_reports']) {
      h.host.handlers[t] = (_) => <Object>[];
    }
  }

  Future<(Harness, FakeKernel)> open(WidgetTester tester, {SecretStore? keyStore, bool empty = true}) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel, keyStore: keyStore);
    if (empty) emptyOrg(h);
    await h.start(tester, size: desktop);
    await tap(tester, k('use-this-computer'));
    expect(find.text('选模型，填 key'), findsOneWidget);
    expect(kernel.starts, 0, reason: '没有 key 不起内核');
    return (h, kernel);
  }

  testWidgets('填 key → 跳过导入 → 首页写明还没有员工，每一页都指得到导入', (tester) async {
    final (h, kernel) = await open(tester);
    await tester.enterText(k('model-key'), ' sk-new ');
    await tap(tester, k('model-save'));
    expect(h.tested.single.key, 'sk-new');
    expect(h.tested.single.slot, 'glm/glm-5.4');
    expect(await ModelKeyStore(h.secrets).load(), containsPair('GLM_API_KEY', 'sk-new'));
    expect(h.secrets.values['local.mode'], 'on');
    expect(kernel.starts, 1);

    expect(find.text('第 2 步，共 3 步'), findsOneWidget);
    expect(k('import-drop'), findsOneWidget);
    await tap(tester, k('onboarding-skip-import'));

    expect(k('no-staff-home'), findsOneWidget);
    expect(find.text('还没有数字员工'), findsOneWidget);
    await tap(tester, k('import-pack'));
    expect(find.byType(ImportPanel), findsOneWidget);
    await tap(tester, find.text('关闭'));

    for (final section in ['待办', '任务', '岗位', '对话']) {
      if (section == '待办') {
        await h.openPanel(tester, section);
      } else {
        final key = {'任务': 'tasks', '岗位': 'roles', '对话': 'chat'}[section];
        await tap(tester, k('panel-section-$key'));
      }
      expect(k('import-pack'), findsOneWidget, reason: section);
    }
    // 对话页的输入框停用，并写明原因。
    final input = tester.widget<TextField>(find.byType(TextField));
    expect(input.enabled, isFalse);
    expect(input.decoration!.hintText, contains('还没有数字员工'));
    await tester.tapAt(const Offset(640, 4));
    await tester.pumpAndSettle();

    await h.openSettings(tester, page: '导入');
    expect(k('import-drop'), findsOneWidget);
    for (final page in ['定时任务', '记忆', '路由规则']) {
      await tap(tester, find.text(page).hitTestable().first);
      expect(k('import-pack').hitTestable(), findsOneWidget, reason: page);
    }
    // 没有岗位时不发消息、不派活。
    expect(h.host.requests.where((r) => r['type'] == 'send'), isEmpty);
    await h.stop(tester);
  });

  testWidgets('点太阳也指到导入；自己新建岗位时预填选好的模型', (tester) async {
    final (h, _) = await open(tester);
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    await tap(tester, k('onboarding-skip-import'));
    await tap(tester, k('create-first-role'));
    expect(k('create-bot-name-input'), findsOneWidget);
    expect(h.state.defaultModel, 'glm/glm-5.4');
    await h.stop(tester);
  });

  testWidgets('有协调员时，走完引导直接打开对话，欢迎消息是固定文字', (tester) async {
    final (h, _) = await open(tester, empty: false);
    h.host.handlers['list_roles'] = (_) => [
      {
        'id': 'lead',
        'name': '协调',
        'description': '',
        'model': {'default': 'glm/glm-5.4', 'escalate': null},
        'budget_per_day_usd': null,
        'coordinator': true,
      },
    ];
    h.host.handlers['list_agents'] = (_) => [
      {'id': 'lead-1', 'role': 'lead', 'name': '小调'},
    ];
    h.host.handlers['list_threads'] = (_) => <Object>[];
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    await tap(tester, k('onboarding-skip-import'));
    expect(k('welcome'), findsOneWidget);
    expect(find.textContaining('小调'), findsWidgets);
    expect(h.host.requests.where((r) => r['type'] == 'send'), isEmpty);
    await h.stop(tester);
  });

  testWidgets('试了不成：写明原因，不往下走；可以先不管继续', (tester) async {
    final (h, kernel) = await open(tester);
    await tap(tester, k('model-save'));
    expect(find.text('请填 key'), findsOneWidget);
    expect(h.tested, isEmpty);

    h.testFailure = const ModelTestFailure(ModelProblem.balance, '请充值');
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    expect(find.textContaining('余额或额度不足'), findsOneWidget);
    expect(kernel.starts, 0);
    expect(h.secrets.values, isEmpty);
    await tap(tester, k('model-skip-test'));
    expect(kernel.starts, 1);
    expect(h.state.onboarding, OnboardingStep.importPack);
    await h.stop(tester);
  });

  testWidgets('换一家时清掉填过的 key；明文连别的机器要先信任；没有 key 也行', (tester) async {
    final (h, _) = await open(tester);
    await tester.enterText(k('model-key'), 'sk-glm');
    await tap(tester, k('provider-custom'));
    expect(tester.widget<TextField>(k('model-key')).controller!.text, isEmpty);
    await tester.enterText(k('model-url'), 'http://192.168.1.9:8000/v1/');
    await tester.enterText(k('model-name'), 'qwen');
    await tester.pumpAndSettle();
    await tap(tester, k('model-test'));
    expect(h.tested, isEmpty);
    expect(find.textContaining('先勾'), findsOneWidget);
    await tap(tester, k('model-trust'));
    await tap(tester, k('model-test'));
    expect(k('model-ok'), findsOneWidget);
    expect(h.tested.single.toEnv().keys, ['OPENIP_MODEL']);
    await h.stop(tester);
  });

  testWidgets('安全存储用不了：说明白，不悄悄存；选“这次先用”只放内存', (tester) async {
    final (h, kernel) = await open(tester, keyStore: BrokenStore());
    expect(find.textContaining('系统的安全存储读不出来，key 要重新填'), findsOneWidget);
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    expect(find.textContaining('key 没存'), findsOneWidget);
    expect(kernel.starts, 0);
    await tap(tester, k('model-once'));
    expect(kernel.starts, 1);
    expect(await h.state.modelKeys!.load(), containsPair('GLM_API_KEY', 'sk-new'));
    expect('${h.secrets.values}', isNot(contains('sk-new')));
    await h.stop(tester);
  });

  testWidgets('打开 App 时安全存储读不出来：不是空白窗口，写明原因，能重试', (tester) async {
    final secrets = LockedStore();
    await HostStore(secrets..locked = false)
        .save(HostEntry(address: HostAddress.parse('https://ip.example.com'), deviceName: '电脑'), 'ipd_abc');
    secrets.locked = true;
    final h = Harness(hostStore: secrets);
    await h.start(tester, size: desktop);
    expect(find.text('连接主机'), findsOneWidget);
    expect(find.textContaining('不知道以前连过哪台主机'), findsOneWidget);
    expect(find.textContaining('gnome-keyring'), findsOneWidget);
    expect(find.textContaining('Libsecret error'), findsOneWidget);

    // 还没装好：话还在。
    await tap(tester, k('storage-retry'));
    expect(k('storage-note'), findsOneWidget);
    expect(h.state.host, isNull);

    // 装好了：回到以前的主机，不用重新配对。
    secrets.locked = false;
    await tap(tester, k('storage-retry'));
    expect(h.state.storageNote, isNull);
    expect(h.state.host?.address.text, 'https://ip.example.com');
    expect(h.paired, isEmpty);
    await h.stop(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets('设置里换模型：key 留空就沿用，存好后重启内核；缺 key 起不来时能当场填', (tester) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    await h.start(tester, size: desktop);
    expect(kernel.starts, 1);
    await h.openSettings(tester);
    expect(find.text('glm/glm-5.4'), findsOneWidget);
    await tap(tester, k('change-model'));
    await tester.enterText(k('model-name'), 'glm-next');
    await tap(tester, k('model-save'));
    expect(kernel.starts, 2);
    final env = await ModelKeyStore(h.secrets).load();
    expect(env, containsPair('GLM_API_KEY', 'sk-old'));
    expect(ModelSetup.fromEnv(env)!.slot, 'glm/glm-next');
    await tap(tester, find.byTooltip('关闭'));

    kernel.go(KernelState.failed, why: const KernelFailure('model_key_missing', '没有模型 key'));
    await tester.pumpAndSettle();
    await tap(tester, k('fix-model'));
    expect(k('model-key'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('第 2 步时内核起不来：先看到原因，修好再回到第 2 步', (tester) async {
    final (h, kernel) = await open(tester);
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    kernel.go(KernelState.failed, why: const KernelFailure('home_locked', '数据目录被占用'));
    await tester.pumpAndSettle();
    expect(find.text('数据目录被占用'), findsOneWidget);
    await tap(tester, find.text('重启'));
    expect(find.text('第 2 步，共 3 步'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('选模型那一步反悔：回到连接页，下次打开不再进本机', (tester) async {
    final (h, kernel) = await open(tester);
    await tap(tester, find.text('改为连接已有主机'));
    expect(find.text('连接主机'), findsOneWidget);
    expect(kernel.starts, 0);
    expect(h.secrets.values.containsKey('local.mode'), isFalse);
    await h.stop(tester);
  });

  testWidgets('选文件：不是 I.P. 包的说明白；是的话写明这个版本还不能导入', (tester) async {
    final (h, _) = await open(tester);
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));

    h.pickedPack = XFile.fromData(Uint8List.fromList([1, 2, 3, 4]), path: '/tmp/a.zip');
    await tap(tester, k('import-pick'));
    expect(find.textContaining('.ipctx'), findsWidgets);
    expect(k('import-error'), findsOneWidget);
    h.pickedPack = XFile.fromData(Uint8List.fromList([1, 2, 3, 4]), path: '/tmp/a.ipctx');
    await tap(tester, k('import-pick'));
    expect(k('import-error'), findsOneWidget);
    h.pickedPack = XFile.fromData(Uint8List.fromList([0x50, 0x4b, 3, 4, 0]), path: '/tmp/a.ipctx');
    await tap(tester, k('import-pick'));
    expect(k('import-error'), findsNothing);
    expect(k('import-unsupported'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('Windows 上写明命令没有隔离', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    final (h, _) = await open(tester);
    expect(find.textContaining('以你自己的身份运行'), findsOneWidget);
    await h.stop(tester);
    debugDefaultTargetPlatformOverride = null;
  });
}
