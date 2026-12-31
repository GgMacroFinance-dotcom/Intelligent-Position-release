// 第一次打开，用**真的内核**在真的 App 里走一遍（docs/ip/desktop.md 第 7 节，第 9 节 C5 的完成条件）：
//
//   1. 选模型、填 key → 导入一个 I.P. 包 → 和协调员对话一次 → 关掉再打开，不再走引导，对话还在；
//   2. 跳过导入 → 首页指到导入，自己新建一位员工也能对话。
//
// 模型是这个测试里起的假 HTTP 服务，回固定文字，不调真模型。安全存储是内存里的，不碰这台机器的。
//
//   cd rust && cargo build -p ip-cli && IP_BIN=$PWD/target/debug/ip ../packs/build.sh /tmp/packs
//   cd ../apps/flutter
//   OPENIP_KERNEL=$PWD/../../rust/target/debug/ip OPENIP_PACK=/tmp/packs/office.ipctx \
//     tool/personal.sh test integration_test/onboarding_real_kernel_test.dart -d linux
//
// 环境变量 OPENIP_SHOTS 指到目录时存每一步的截图（只在 Linux X11 上有用，要装 ImageMagick）。

import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:ip_app/main.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/protocol/models.dart';
import 'package:ip_app/src/storage.dart';
import 'package:ip_app/src/ui/shell/cosmos.dart';

const answer = '收到，这是假模型的固定回复。';

/// 假的模型服务：“试一下”和员工的一轮都答；记下收到的 key 和请求。
class FakeModel {
  late final HttpServer _server;
  final keys = <String?>[];
  final turns = <Map<String, dynamic>>[];

  String get url => 'http://127.0.0.1:${_server.port}/v1';

  Future<void> start() async {
    _server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    _server.listen((req) async {
      keys.add(req.headers.value('authorization'));
      final body = jsonDecode(await utf8.decodeStream(req)) as Map<String, dynamic>;
      final res = req.response;
      if (body['stream'] == true) {
        turns.add(body);
        res.headers.set('content-type', 'text/event-stream; charset=utf-8');
        final chunk = jsonEncode({
          'choices': [
            {
              'delta': {'content': answer},
              'finish_reason': 'stop',
            },
          ],
        });
        res.write('data: $chunk\n\ndata: [DONE]\n\n');
      } else {
        res.write(jsonEncode({'choices': <Object>[]}));
      }
      await res.close();
    });
  }

  Future<void> stop() => _server.close(force: true);
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  CosmosBackdrop.animate = false;

  final model = FakeModel();
  setUpAll(model.start);
  tearDownAll(model.stop);

  Finder k(String key) => find.byKey(ValueKey(key));

  Future<void> until(WidgetTester tester, bool Function() done, String what) async {
    final end = DateTime.now().add(const Duration(seconds: 60));
    while (!done()) {
      if (DateTime.now().isAfter(end)) fail('等了 60 秒：$what');
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> tap(WidgetTester tester, Finder f) async {
    await tester.ensureVisible(f);
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(f);
    await tester.pump(const Duration(milliseconds: 100));
  }

  Future<void> shot(WidgetTester tester, String name) async {
    final dir = Platform.environment['OPENIP_SHOTS'];
    if (dir == null) return;
    for (var i = 0; i < 12; i++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
    await Process.run('import', ['-window', 'root', '$dir/$name.png']);
  }

  /// 打开 App：[secrets] 和 [home] 是上次留下的，就和关掉再打开一样。
  Future<AppState> open(WidgetTester tester, MemorySecretStore secrets, Directory home) async {
    final executable = bundledKernelPath();
    expect(executable, isNotNull, reason: '要用环境变量 OPENIP_KERNEL 指到真的内核');
    final keys = ModelKeyStore(secrets);
    final state = AppState(
      store: HostStore(secrets),
      prefs: secrets,
      kernel: KernelSupervisor(executable: executable!, home: home.path, environment: keys.load),
      modelKeys: keys,
      pickPack: () async => XFile(Platform.environment['OPENIP_PACK']!),
    );
    await tester.pumpWidget(IpApp(key: UniqueKey(), state: state));
    await state.init();
    return state;
  }

  Future<void> close(WidgetTester tester, AppState state) async {
    await state.stopKernel();
    expect(state.kernel!.state, KernelState.stopped);
    await tester.pumpWidget(const SizedBox());
  }

  /// 第 1 步：选“其他”，填假模型的地址，“下一步”先真的发一次请求。
  Future<void> chooseModel(WidgetTester tester) async {
    await until(tester, () => k('use-this-computer').evaluate().isNotEmpty, '连接页');
    await tap(tester, k('use-this-computer'));
    await until(tester, () => k('model-save').evaluate().isNotEmpty, '选模型那一步');
    await tap(tester, k('provider-custom'));
    await tester.enterText(k('model-url'), model.url);
    await tester.enterText(k('model-key'), 'sk-test');
    await tester.enterText(k('model-name'), 'fake-model');
    await tap(tester, k('model-save'));
    await until(tester, () => k('import-pick').evaluate().isNotEmpty, '导入那一步');
    expect(model.keys.last, 'Bearer sk-test');
  }

  Future<void> say(WidgetTester tester, AppState state, String text) async {
    final before = model.turns.length;
    await tester.enterText(find.byType(TextField).last, text);
    await tester.pump(const Duration(milliseconds: 100));
    await tap(tester, find.byIcon(Icons.arrow_upward).last);
    await until(
      tester,
      () => state.messages.any((m) => m.body is TextBody && (m.body as TextBody).text == answer),
      '员工回复',
    );
    expect(model.turns.length, before + 1);
    expect(model.turns.last['model'], 'fake-model');
    expect(model.keys.last, 'Bearer sk-test');
    expect(jsonEncode(model.turns.last['messages']), contains(text));
  }

  testWidgets('选模型 → 导入 I.P. 包 → 和协调员对话；再打开不走引导', (tester) async {
    final secrets = MemorySecretStore();
    final home = await Directory.systemTemp.createTemp('openip');
    var state = await open(tester, secrets, home);
    await chooseModel(tester);

    // 第 2 步：内核检查包，人看过预览再写入，写完内核重启。
    await until(tester, () => state.connected, '内核起来并连上');
    await tap(tester, k('import-pick'));
    await until(tester, () => k('import-preview').evaluate().isNotEmpty, '预览');
    expect(state.agents, isEmpty, reason: '确认以前什么都不写');
    await shot(tester, 'r1-preview');
    final missing = state.packImport.report!.unpriced.keys;
    expect(missing, isNotEmpty);
    for (final slot in missing) {
      await tester.enterText(k('import-price-in-$slot'), '1.5');
      await tester.enterText(k('import-price-out-$slot'), '3');
    }
    await tap(tester, k('import-confirm'));
    await until(tester, () => k('import-done').evaluate().isNotEmpty, '导入好了');
    await until(tester, () => find.text('内核已经重启，新的岗位可以用了。').evaluate().isNotEmpty, '内核重启');
    await shot(tester, 'r2-done');
    await until(tester, () => state.agents.isNotEmpty, '员工名单');
    expect(state.roles.where((r) => r.coordinator), hasLength(1));
    await until(tester, () => state.pricing != null, '核对内核重启后的预算');
    expect(state.pricingError, isNull);
    expect(state.pricing!.budgets, isNotEmpty);
    expect(state.roles.where((r) => r.coordinator).single.budgetPerDayUsd, 3);

    // 第 3 步：直接是和协调员的对话，写了就能发。欢迎消息不调模型。
    await tap(tester, k('onboarding-start'));
    await until(tester, () => k('welcome').evaluate().isNotEmpty, '欢迎消息');
    expect(model.turns, isEmpty);
    await shot(tester, 'r3-welcome');
    await say(tester, state, '你好');
    await shot(tester, 'r4-reply');
    await close(tester, state);

    state = await open(tester, secrets, home);
    await until(tester, () => state.connected && state.agents.isNotEmpty, '再打开，内核起来并连上');
    expect(state.onboarding, isNull);
    await until(tester, () => state.threads.isNotEmpty, '上次的对话还在');
    expect(state.noStaff, isFalse);
    await shot(tester, 'r5-reopen');
    await close(tester, state);
    await home.delete(recursive: true);
  });

  testWidgets('跳过导入：首页指到导入；自己新建的员工能对话', (tester) async {
    model.turns.clear();
    final home = await Directory.systemTemp.createTemp('openip');
    final state = await open(tester, MemorySecretStore(), home);
    await chooseModel(tester);
    await tap(tester, k('onboarding-skip-import'));
    await until(tester, () => k('no-staff-home').evaluate().isNotEmpty, '空状态');
    expect(state.agents, isEmpty);
    expect(state.roles, isEmpty);
    await shot(tester, 'r6-empty');

    await tap(tester, k('create-first-role'));
    await until(tester, () => k('create-bot-name-input').evaluate().isNotEmpty, '新建框');
    await tester.enterText(k('create-bot-name-input'), '小助');
    await tester.pump(const Duration(milliseconds: 300));
    await tap(tester, k('create-bot-submit'));
    await until(tester, () => state.agents.isNotEmpty, '员工建在内核里');
    expect(state.roles.single.model, 'custom/fake-model');
    expect(state.noStaff, isFalse);
    expect(model.turns, isEmpty, reason: '没说话以前不调模型');
    await shot(tester, 'r7-created');

    await until(tester, () => find.byType(SnackBar).evaluate().isEmpty, '“已新建”的提示收起');
    // 没有协调员，点他的星球直接和他说。
    await tap(tester, k('planet-${state.agents.single.id}'));
    await until(tester, () => find.byIcon(Icons.arrow_upward).evaluate().isNotEmpty, '对话窗');
    await say(tester, state, '你好');
    await shot(tester, 'r8-own-agent');
    await close(tester, state);
    await home.delete(recursive: true);
  });
}
