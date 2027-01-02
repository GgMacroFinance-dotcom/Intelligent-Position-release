// 第一次在这台电脑上用（docs/ip/desktop.md 第 7 节）：引导页、存 key、导入入口、还没有员工时的空状态。
// 内核、主机、服务商都是假的；“试一下”真的发请求那一段在 model_setup_test.dart。

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/desktop/model_setup.dart';
import 'package:ip_app/src/desktop/pricing.dart';
import 'package:ip_app/src/host.dart';
import 'package:ip_app/src/pack_client.dart';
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

/// 开头像 zip 的文件：能过 App 的粗查。
final zip = XFile.fromData(Uint8List.fromList([0x50, 0x4b, 3, 4, 0]), path: '/tmp/a.ipctx');

Finder k(String key) => find.byKey(ValueKey(key));

Future<void> tap(WidgetTester tester, Finder f) async {
  await tester.ensureVisible(f);
  await tester.tap(f);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('本机保存第二个端点时保留旧端点，预检不发送凭据', (tester) async {
    final h = Harness(kernel: FakeKernel()..instant = true);
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    await h.saveModel();
    await h.secrets.write('local.mode', 'on');
    await h.start(tester, size: const Size(1280, 800));
    await h.openSettings(tester, page: '模型');
    expect(k('saved-model-glm'), findsOneWidget);
    await tap(tester, k('add-model-endpoint'));
    await tap(tester, k('provider-openai'));
    await tester.enterText(k('model-key'), 'key-for-openai');
    await tap(tester, k('model-save'));
    expect(k('saved-model-openai'), findsOneWidget);
    expect(k('saved-model-glm'), findsOneWidget);
    expect(h.tools.retainedSeen.single['endpoint'], 'glm');
    expect(h.tools.retainedSeen.single, isNot(contains('key')));
    final saved = await ModelKeyStore(h.secrets).load();
    expect(ModelSetup.catalogueFromEnv(saved).map((m) => m.provider.id), ['openai', 'glm']);
    await h.stop(tester);
  });

  testWidgets('同一服务商和多个自定义端点可并存，支持改名、切默认、保留独立凭据和移除', (tester) async {
    final h = Harness(kernel: FakeKernel()..instant = true);
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    await h.saveModel();
    await h.secrets.write('local.mode', 'on');
    await h.start(tester, size: const Size(1280, 800));
    await h.openSettings(tester, page: '模型');
    expect(k('saved-model-glm'), findsOneWidget);

    // 同一服务商新增第二个端点：自动建议 glm-2、不沿用旧 key，取消设为默认后默认仍为 glm。
    await tap(tester, k('add-model-endpoint'));
    expect(tester.widget<TextField>(k('model-endpoint')).controller!.text, 'glm-2');
    await tap(tester, k('model-save'));
    expect(find.text('请填 key'), findsOneWidget);
    // 重名端点被拦截。
    await tester.enterText(k('model-endpoint'), 'glm');
    await tester.enterText(k('model-key'), 'sk-glm-2');
    await tap(tester, k('model-save'));
    expect(find.text('端点名 glm 已存在，请换一个名字'), findsOneWidget);
    await tester.enterText(k('model-endpoint'), 'glm-2');
    await tester.enterText(k('model-name'), 'glm-fast');
    await tap(tester, k('model-make-default'));
    await tap(tester, k('model-save'));
    expect(k('saved-model-glm'), findsOneWidget);
    expect(k('saved-model-glm-2'), findsOneWidget);
    expect(h.state.model!.slot, 'glm/glm-5.4');

    // 新增两个独立的自定义端点。
    await tap(tester, k('add-model-endpoint'));
    await tap(tester, k('provider-custom'));
    await tester.enterText(k('model-endpoint'), 'deepseek');
    await tester.enterText(k('model-url'), 'https://api.deepseek.com/v1');
    await tester.enterText(k('model-key'), 'sk-ds');
    await tester.enterText(k('model-name'), 'deepseek-chat');
    await tap(tester, k('model-make-default'));
    await tap(tester, k('model-save'));

    await tap(tester, k('add-model-endpoint'));
    await tap(tester, k('provider-custom'));
    await tester.enterText(k('model-endpoint'), 'proxy');
    await tester.enterText(k('model-url'), 'https://proxy.example.com/v1');
    await tap(tester, k('api-responses'));
    await tester.enterText(k('model-key'), 'sk-proxy');
    await tester.enterText(k('model-name'), 'o3-mini');
    await tap(tester, k('model-make-default'));
    await tap(tester, k('model-save'));

    expect(k('saved-model-deepseek'), findsOneWidget);
    expect(k('saved-model-proxy'), findsOneWidget);

    // 编辑非默认端点并改名：沿用自己的 key，原端点名不再残留，默认模型不变。
    await tap(tester, k('edit-model-glm-2'));
    await tester.enterText(k('model-endpoint'), 'glm-work');
    await tap(tester, k('model-save'));
    expect(k('saved-model-glm-2'), findsNothing);
    expect(k('saved-model-glm-work'), findsOneWidget);
    expect(h.state.model!.endpoint, 'glm');

    // 一键将同服务商第二个端点设为默认，再移除旧端点。
    await tap(tester, k('set-default-model-glm-work'));
    expect(h.state.model!.endpoint, 'glm-work');
    await tap(tester, k('remove-model-glm'));
    await tap(tester, find.widgetWithText(FilledButton, '移除'));
    expect(k('saved-model-glm'), findsNothing);

    final saved = await ModelKeyStore(h.secrets).load();
    final loaded = ModelSetup.catalogueFromEnv(saved);
    expect(loaded.map((m) => (m.endpoint, m.provider.id, m.api, m.model, m.key)), [
      ('glm-work', 'glm', chatApi, 'glm-fast', 'sk-glm-2'),
      ('deepseek', 'custom', chatApi, 'deepseek-chat', 'sk-ds'),
      ('proxy', 'custom', responsesApi, 'o3-mini', 'sk-proxy'),
    ]);
    await h.stop(tester);
  });

  testWidgets('主机管理设备共用模型与工具入口，主机工具只显示配置结果', (tester) async {
    final h = Harness();
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    h.host.handlers['list_model_slots'] = (_) => [
      {
        'name': 'office',
        'images': false,
        'models': [
          {'model': 'office/small', 'priced': true, 'roles': [], 'agents': []},
        ],
      },
    ];
    h.tools.viewJson = {
      'servers': [
        {
          'id': 'search',
          'app': false,
          'state': 'connected',
          'roles': [],
          'tools': ['lookup'],
        },
      ],
      'needs': [],
    };
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));
    await h.openSettings(tester, page: '模型');
    expect(k('endpoint-office'), findsOneWidget);
    await tap(tester, k('endpoint-office'));
    expect(find.text('office/small'), findsOneWidget);
    await tap(tester, k('model-page-prices'));
    expect(find.text('美元 / 百万 token。价格由主机的 ip.yaml 管理。'), findsOneWidget);
    expect(k('save-prices'), findsNothing);
    await tap(tester, find.widgetWithText(TextButton, '关闭'));
    await tap(tester, find.text('工具'));
    expect(k('tool-search'), findsOneWidget);
    expect(find.text('lookup'), findsOneWidget);
    expect(k('add-tool'), findsNothing);
    await h.stop(tester);
  });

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

  testWidgets('切换前按实际岗位核价：取消不换 key，补价重启，不把 key 发给预检', (tester) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    emptyOrg(h);
    h.tools.proposed = const Pricing(
      prices: {'glm/next': null},
      missing: {
        'glm/next': ['role-a'],
      },
      budgets: {'role-a': 2},
    );
    await h.start(tester, size: desktop);
    await h.openSettings(tester);
    await tap(tester, k('change-model'));
    await tester.enterText(k('model-name'), 'next');
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    expect(find.textContaining('role-a'), findsWidgets);
    expect(h.tools.candidateSeen!.keys, unorderedEquals(['endpoint', 'model', 'base_url']));
    await tap(tester, find.text('取消').last);
    expect(kernel.starts, 1);
    expect(await ModelKeyStore(h.secrets).load(), containsPair('GLM_API_KEY', 'sk-old'));
    await tap(tester, k('model-save'));
    await tester.enterText(k('rate-input-glm/next'), '-1');
    await tester.enterText(k('rate-output-glm/next'), 'Infinity');
    await tap(tester, k('save-prices'));
    expect(find.text('请填非负有限数字'), findsNWidgets(2));
    expect(kernel.starts, 1);
    await tester.enterText(k('rate-input-glm/next'), '1.5');
    await tester.enterText(k('rate-output-glm/next'), '4');
    await tester.enterText(k('rate-cached_input-glm/next'), '0.1');
    await tester.enterText(k('rate-cache_write-glm/next'), '2');
    await tap(tester, k('save-prices'));
    expect(h.tools.saved!['glm/next'], {'input': 1.5, 'output': 4.0, 'cached_input': 0.1, 'cache_write': 2.0});
    expect(kernel.starts, 2);
    expect(h.state.model!.slot, 'glm/next');
    expect(await ModelKeyStore(h.secrets).load(), containsPair('GLM_API_KEY', 'sk-new'));
    await h.stop(tester);
  });

  testWidgets('管理价格不调用模型，免费必须确认，重启后重新核对预算', (tester) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    emptyOrg(h);
    h.tools.current = const Pricing(
      prices: {'glm/glm-5.4': null},
      missing: {
        'glm/glm-5.4': ['role-a'],
      },
    );
    await h.start(tester, size: desktop);
    await h.openSettings(tester);
    expect(h.state.pricingError, isNotNull);
    await tap(tester, k('manage-prices'));
    await tester.enterText(k('rate-input-glm/glm-5.4'), '0');
    await tester.enterText(k('rate-output-glm/glm-5.4'), '0');
    await tap(tester, k('save-prices'));
    expect(kernel.starts, 1);
    await tap(tester, find.textContaining('确认该模型免费'));
    await tap(tester, k('save-prices'));
    expect(h.tools.saved!['glm/glm-5.4'], {'input': 0.0, 'output': 0.0});
    expect(h.tested, isEmpty);
    expect(kernel.starts, 2);
    expect(h.state.pricingError, isNull);
    await h.stop(tester);
  });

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

  testWidgets('选文件：不是 I.P. 包的说明白；内核说不行的照它的话显示', (tester) async {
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
    expect(h.packs.connected, isEmpty, reason: '明显选错的不用传给内核');

    h.pickedPack = zip;
    h.packs.previewError = const PackError('路径不安全：../x');
    await tap(tester, k('import-pick'));
    expect(find.text('路径不安全：../x'), findsOneWidget);
    expect(k('import-preview'), findsNothing);
    await h.stop(tester);
  });

  testWidgets('导入：预览 → 选用哪边的、填价格 → 写入 → 重启内核 → 结果', (tester) async {
    final (h, kernel) = await open(tester);
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    h.packs.report = {
      'name': '宏观组',
      'exported_ms': 1000,
      'previous_ms': 2000,
      'schedules': 2,
      'roles': [
        {
          'id': 'macro',
          'name': '宏观研究员',
          'description': '写宏观研报，**先给结论**',
          'model': 'openai/gpt-6-luna',
          'uses': 'glm/glm-5.4',
          'budget_per_day_usd': 3.0,
          'agents': 1,
          'agents_with_tools': 1,
        },
      ],
      'items': [
        {'key': 'role/macro', 'title': '岗位 宏观研究员', 'state': 'conflict', 'take': false},
        {'key': 'agent/macro-1', 'title': '员工 小宏', 'state': 'removed', 'take': false},
        {'key': 'rule/cpi', 'title': '规则 cpi', 'state': 'new', 'take': true},
      ],
      'context': {
        'added': [
          {'id': '1', 'scope': 'company', 'kind': 'fact', 'title': '口径'},
        ],
        'unchanged': 3,
      },
      'missing_tools': [
        {
          'id': 'macro-data',
          'roles': ['macro'],
          'purpose': '取宏观数据',
          'homepage': 'https://example.com/macro',
        },
      ],
      'missing_prices': [
        {'role': 'macro', 'model': 'glm/glm-5.4'},
      ],
      'skipped': [
        {'what': 'mcp_servers', 'why': '导入不接受会执行程序的设置'},
      ],
      'left_out': ['引擎 codex'],
      'notes': [],
    };
    h.tools.viewJson = {
      'servers': <Object>[],
      'needs': [
        {
          'id': 'macro-data',
          'pack': '宏观组',
          'roles': ['macro'],
          'gaps': [
            {'role': 'macro'},
          ],
        },
      ],
    };
    h.pickedPack = zip;
    await tap(tester, k('import-pick'));
    expect(h.packs.connected.last.$2, 'k50001', reason: '用这次启动的令牌');
    expect(k('import-connect-macro-data'), findsNothing, reason: '还没导入，没有岗位可以给');
    expect(k('import-preview'), findsOneWidget);
    expect(h.packs.imports, isEmpty, reason: '确认以前什么都不写');
    expect(find.text('团队上下文 4 条：新加 1，更新 0，不动 3'), findsOneWidget);
    expect(find.textContaining('glm/glm-5.4（宏观研究员）'), findsOneWidget, reason: '写岗位的名字，不写代号');
    expect(find.textContaining('取宏观数据'), findsOneWidget);
    expect(find.text('https://example.com/macro'), findsOneWidget);
    expect(find.text('mcp_servers：导入不接受会执行程序的设置'), findsOneWidget);
    await tap(tester, find.text('岗位说明（1 个）'));
    expect(find.textContaining('包里写的是 openai/gpt-6-luna，这里用 glm/glm-5.4'), findsOneWidget);
    await tap(tester, k('import-role-macro'));
    expect(find.text('写宏观研报，**先给结论**'), findsOneWidget, reason: '照原文显示，不当 Markdown');

    await tap(tester, k('import-confirm'));
    expect(k('accept-price-risk'), findsOneWidget);
    await tap(tester, find.text('返回填价'));
    expect(h.packs.imports, isEmpty);
    // 默认留本机的；员工改成用包里的。
    final agent = k('import-choice-agent/macro-1');
    await tap(tester, find.descendant(of: agent, matching: find.text('用包里的')));
    await tester.enterText(k('import-price-in-glm/glm-5.4'), '0.6');
    await tester.enterText(k('import-price-out-glm/glm-5.4'), '很贵');
    await tester.pump();
    expect(find.text('要填数字'), findsOneWidget);
    await tap(tester, k('import-confirm'));
    expect(h.packs.imports, isEmpty);
    expect(k('accept-price-risk'), findsNothing);
    expect(find.text('请补全输入和输出价格，或同时留空'), findsOneWidget);
    await tester.enterText(k('import-price-out-glm/glm-5.4'), '2.2');

    // 内核没答应：留在预览，选过的还在。
    h.packs.importError = const PackError('员工 macro-1 还在干活，等他们做完或停下再导入');
    await tap(tester, k('import-confirm'));
    expect(find.textContaining('还在干活'), findsOneWidget);
    expect(kernel.starts, 1);
    h.packs.importError = null;
    await tap(tester, k('import-confirm'));
    final (id, take, prices) = h.packs.imports.single;
    expect(id, 'p1');
    expect(take, {'agent/macro-1'});
    expect((prices['glm/glm-5.4']!.input, prices['glm/glm-5.4']!.output), (0.6, 2.2));
    expect(kernel.starts, 2, reason: '写完要重启内核');

    expect(k('import-done'), findsOneWidget);
    expect(find.textContaining('内核已经重启'), findsOneWidget);
    expect(find.textContaining('/data/backups/import-1'), findsOneWidget);
    // 缺的工具当场就能接。
    await tap(tester, k('import-connect-macro-data'));
    expect(tester.widget<TextField>(k('tool-id')).controller!.text, 'macro-data');
    await tap(tester, find.text('取消'));
    await tap(tester, find.text('开始用'));
    expect(h.state.onboarding, isNull);
    await h.stop(tester);
  });

  testWidgets('连接主机导出：回传快照版本，缺少仓库时要先确认不带上下文', (tester) async {
    for (final missing in [false, true]) {
      final h = Harness();
      h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
      await h.savePaired();
      await h.start(tester, size: desktop);
      h.packs.contentsJson = {
        'roles': ['A'],
        'context': missing ? 0 : 2,
        if (!missing) 'context_snapshot': 'abc',
        'context_missing': missing,
      };
      await h.openSettings(tester);
      await tap(tester, k('export-pack'));
      if (missing) {
        expect(tester.widget<FilledButton>(k('export-save')).onPressed, isNull);
        await tap(tester, k('export-without-context'));
      } else {
        expect(k('export-snapshot'), findsOneWidget);
      }
      await tap(tester, k('export-save'));
      expect(h.packs.exports, hasLength(1));
      expect(h.packs.exportedSnapshot, missing ? isNull : 'abc');
      await h.stop(tester);
    }
  });

  testWidgets('导出：先看有什么；有像密钥的内容时要勾上抹掉才能存', (tester) async {
    final (h, _) = await open(tester);
    await tester.enterText(k('model-key'), 'sk-new');
    await tap(tester, k('model-save'));
    await tap(tester, k('onboarding-skip-import'));
    h.packs.contentsJson = {
      'roles': ['宏观研究员'],
      'agents': 1,
      'schedules': 0,
      'memories': 1,
      'context': 4,
      'findings': [
        {'place': '岗位 macro 的说明', 'count': 1},
      ],
      'left_out': ['引擎 codex'],
      'notes': <String>[],
    };
    await h.openSettings(tester, page: '导入');
    await tap(tester, k('export-pack'));
    expect(find.text('岗位 1 个：宏观研究员'), findsOneWidget);
    expect(find.text('岗位 macro 的说明：1 处'), findsOneWidget);
    await tester.enterText(k('export-name'), '宏观/组');
    await tap(tester, k('export-save'));
    expect(h.packs.exports, isEmpty);
    await tap(tester, k('export-redact'));
    await tap(tester, k('export-save'));
    expect(h.packs.exports, [('宏观/组', true)]);
    expect(h.savedPacks.keys, ['宏观_组.ipctx']);
    expect(k('export-saved'), findsOneWidget);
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
