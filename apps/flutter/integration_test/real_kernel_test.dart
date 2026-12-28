// 真的 App 接真的内核 `ip desktop`（docs/ip/desktop.md 第 9 节 C4 的完成条件）：走引导、对话一轮、看全命令再批准、
// 打开审核页、停掉以后没有残留。只有模型是假的（这个文件里起的 HTTP 服务）。
//
//   (cd ../../rust && cargo build --locked -p ip-cli)
//   OPENIP_KERNEL=$PWD/../../rust/target/debug/ip tool/personal.sh test integration_test/real_kernel_test.dart -d linux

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
import 'package:ip_app/src/ui/shell/cosmos.dart';

import 'local_mode_test.dart' show listening, pumpUntil;

/// `rm` 那一行让有隔离的系统也要先问人（6.2 的高危清单）；三十几行，卡片上一定收着。
final command = ['rm -rf old', for (var i = 1; i <= 30; i++) 'echo step-$i', 'echo done > out.txt'].join('\n');

/// 假的模型服务（Chat Completions）：“试一下”回一个空结果，员工的每一步按 [steps] 流式回。
Future<HttpServer> serveModel(List<Map<String, Object?>> steps) async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  server.listen((req) async {
    final body = jsonDecode(await utf8.decodeStream(req)) as Map<String, Object?>;
    if (body['stream'] != true) {
      req.response.write(jsonEncode({'choices': <Object>[]}));
    } else {
      final delta = steps.isEmpty ? {'content': '没有了'} : steps.removeAt(0);
      final chunk = {
        'choices': [
          {'index': 0, 'delta': delta, 'finish_reason': delta.containsKey('tool_calls') ? 'tool_calls' : 'stop'},
        ],
      };
      req.response.headers.contentType = ContentType('text', 'event-stream', charset: 'utf-8');
      req.response.write('data: ${jsonEncode(chunk)}\n\ndata: [DONE]\n\n');
    }
    await req.response.close();
  });
  return server;
}

Map<String, Object?> toolCall(String name, Map<String, Object?> args) => {
  'tool_calls': [
    {
      'index': 0,
      'id': 'call-$name',
      'type': 'function',
      'function': {'name': name, 'arguments': jsonEncode(args)},
    },
  ],
};

/// 这台机器上员工的命令有没有隔离（6.2）：macOS 有 Seatbelt，Windows 没有，Linux 看有没有装 bubblewrap，测试按没装算。
final isolated = Platform.isMacOS;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  CosmosBackdrop.animate = false;

  Finder k(String key) => find.byKey(ValueKey(key));

  Future<void> tap(WidgetTester tester, Finder f) async {
    await tester.ensureVisible(f);
    await tester.pump(const Duration(milliseconds: 200));
    await tester.tap(f);
    await tester.pump(const Duration(milliseconds: 200));
  }

  testWidgets('真内核：引导、对话、看全命令再批准、打开审核页、停掉没有残留', (tester) async {
    final models = await serveModel([
      toolCall('context_propose', {
        'action': 'create',
        'reason': '人说的',
        'draft': {'title': '报告用中文写', 'body': '所有报告用中文。', 'kind': 'decision', 'scope': 'org'},
      }),
      // 有隔离时（Seatbelt），不高危的命令不问就执行。
      if (isolated) toolCall('shell', {'command': 'echo safe > safe.txt'}),
      toolCall('shell', {'command': command}),
      {'content': '都办好了'},
    ]);
    addTearDown(() => models.close(force: true));
    final home = await Directory.systemTemp.createTemp('openip');
    // 岗位写的端点不在，还设了预算：内核换成引导里选的模型，预算不生效（4.1）。
    await File('${home.path}/ip.yaml').writeAsString('''
roles: [{ id: lead, name: 协调, description: 接下需求, coordinator: true, model: { default: gone/big }, budget_per_day_usd: 3 }]
agents: [{ id: lead-1, role: lead, name: 小协, tools: true }]
''');

    // 不碰这台机器真的安全存储。
    final secrets = MemorySecretStore();
    final keys = ModelKeyStore(secrets);
    final kernel = KernelSupervisor(executable: bundledKernelPath()!, home: home.path, environment: keys.load);
    final opened = <Uri>[];
    final state = AppState(store: HostStore(secrets), prefs: secrets, kernel: kernel, modelKeys: keys)
      ..openInBrowser = (uri) async {
        opened.add(uri);
        return true;
      };
    await tester.pumpWidget(IpApp(state: state));
    await state.init();
    await pumpUntil(tester, () => k('use-this-computer').evaluate().isNotEmpty, '连接页');
    await tap(tester, k('use-this-computer'));
    await pumpUntil(tester, () => k('model-save').evaluate().isNotEmpty, '选模型那一步');
    await tap(tester, k('provider-custom'));
    await tester.enterText(k('model-url'), 'http://127.0.0.1:${models.port}/v1');
    await tester.enterText(k('model-key'), 'sk-test');
    await tester.enterText(k('model-name'), 'fake-model');
    await tester.pump(const Duration(milliseconds: 200));
    expect(k('model-unpriced'), findsOneWidget);
    await tap(tester, k('model-save'));
    await pumpUntil(tester, () => k('onboarding-skip-import').evaluate().isNotEmpty, '导入那一步');
    await tap(tester, k('onboarding-skip-import'));
    await pumpUntil(tester, () => k('welcome').evaluate().isNotEmpty, '内核起来，打开和协调员的对话');
    expect(state.status, ConnStatus.open);
    expect(state.roles.single.model, 'custom/fake-model');
    expect(state.roleUnpriced(state.roles.single), isTrue);

    await tester.enterText(find.byType(TextField).last, '以后报告都用中文写');
    await tester.pump(const Duration(milliseconds: 200));
    await tap(tester, find.byIcon(Icons.arrow_upward).last);

    // 没看全不能批准，展开后才能；批准以前命令没有执行。
    final approve = k('action-approval-approve');
    await pumpUntil(tester, () => approve.evaluate().isNotEmpty, '审批卡片');
    final reason = state.pendingApprovals.single.reason;
    expect(reason, endsWith(command));
    expect(reason, startsWith(isolated ? '为什么问你：递归或强制删除' : '这台电脑上没有隔离'));
    expect(File('${home.path}/data/workspaces/lead-1/safe.txt').existsSync(), isolated);
    expect(tester.widget<FilledButton>(approve).onPressed, isNull);
    await tap(tester, k('action-approval-expand'));
    expect(tester.widget<FilledButton>(approve).onPressed, isNotNull);
    final out = File('${home.path}/data/workspaces/lead-1/out.txt');
    expect(out.existsSync(), isFalse);
    await tap(tester, approve);
    await pumpUntil(
      tester,
      () => state.messages.any((m) => m.body is TextBody && (m.body as TextBody).text == '都办好了'),
      '员工做完',
      // Windows 上第一次执行命令要冷启动 PowerShell，CI 机器上见过三十几秒的（和 ip-runtime 测试的 TURN_WAIT 一样）。
      limit: const Duration(seconds: 120),
    );
    expect(out.existsSync(), isTrue);

    // “审核”：地址是这个内核的，页面打得开。
    // 先点天空关掉和协调员的窗口，再从“面板”进待办页。
    await tester.tapAt(const Offset(20, 4));
    await tester.pump(const Duration(milliseconds: 500));
    await tap(tester, k('panel-bubble'));
    await tap(tester, k('panel-section-inbox'));
    await tap(tester, k('context-review'));
    await pumpUntil(tester, () => opened.isNotEmpty, '审核页地址');
    final port = kernel.ready!.port;
    final review = opened.single;
    expect((review.host, review.port, review.path), ('127.0.0.1', port, '/review'));
    expect(review.fragment, startsWith('login='));
    final client = HttpClient();
    final page = await (await client.getUrl(review.removeFragment())).close();
    expect(page.statusCode, 200);
    await page.drain<void>();
    client.close(force: true);

    await state.stopKernel();
    expect(kernel.state, KernelState.stopped);
    expect(await listening(port), isFalse);
    await tester.pumpWidget(const SizedBox());
  });
}
