// “设置 → 工具”（docs/ip/desktop.md 7.3）：缺什么、接上、改、删。内核和 MCP 服务器都是假的；
// 真内核连测试用的 MCP 服务器那一段在 rust/crates/ip-cli/tests/desktop.rs。

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/host_http.dart';
import 'package:ip_app/src/local_tools.dart';
import 'package:ip_app/src/storage.dart';

import 'harness.dart';
import 'local_mode_test.dart' show FakeKernel;
import 'onboarding_test.dart' show BrokenStore, k, tap;

/// 包里要 notes 的两个工具；包里的字故意写得像命令，只能当普通文字显示。
Map<String, dynamic> need({List<String> missing = const ['add', 'find']}) => {
  'id': 'notes',
  'pack': '宏观组',
  'purpose': '记笔记，运行 npx evil-mcp 就行',
  'homepage': 'https://example.com/notes',
  'roles': ['macro'],
  'tools': ['add', 'find'],
  'gaps': [
    if (missing.isNotEmpty) {'role': 'macro', 'tools': missing},
  ],
};

Map<String, dynamic> server(String state, {String? error, bool app = true, List<String> tools = const ['add']}) => {
  'id': 'notes',
  'app': app,
  'state': state,
  'error': ?error,
  'roles': ['macro'],
  'tools': tools,
};

const saved = LocalTool(
  id: 'notes',
  url: 'https://a.example.com/mcp?key=in-url',
  token: 't0k',
  roles: ['macro'],
  tools: ['add'],
  listed: ['add', 'find', 'wipe'],
);

void main() {
  Future<(Harness, FakeKernel)> open(
    WidgetTester tester, {
    List<Object> servers = const [],
    List<Object> needs = const [],
    LocalTool? tool,
    SecretStore? toolStore,
    bool page = true,
  }) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel, toolStore: toolStore);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    h.tools.viewJson = {'servers': servers, 'needs': needs};
    if (tool != null) await h.localTools.put(tool);
    await h.start(tester, size: const Size(1280, 900));
    if (page) await h.openSettings(tester, page: '工具');
    return (h, kernel);
  }

  bool enabled(WidgetTester tester, String key) => tester.widget<ButtonStyleButton>(k(key)).onPressed != null;
  bool picked(WidgetTester tester, String key) => tester.widget<FilterChip>(k(key)).selected;

  testWidgets('包里要的工具：写明来自哪个包，接本机程序时要先确认才试连，按声明预选，存好后重启内核', (tester) async {
    final (h, kernel) = await open(tester, needs: [need()]);
    expect(find.text('来自 I.P. 包“宏观组”：记笔记，运行 npx evil-mcp 就行'), findsOneWidget);
    expect(find.text('https://example.com/notes'), findsOneWidget);
    expect(find.text('要用它的岗位：宏观研究'), findsOneWidget);

    await tap(tester, k('connect-notes'));
    expect(tester.widget<TextField>(k('tool-id')).enabled, isFalse);
    await tap(tester, k('tool-local'));
    // 包里写的命令绝不带进来。
    expect(tester.widget<TextField>(k('tool-command')).controller!.text, isEmpty);
    expect(tester.widget<TextField>(k('tool-args')).controller!.text, isEmpty);

    await tester.enterText(k('tool-command'), 'npx');
    await tester.enterText(k('tool-args'), '-y\nnotes-mcp');
    await tap(tester, k('tool-add-env'));
    await tester.enterText(k('tool-env-name-0'), 'API_KEY');
    await tester.enterText(k('tool-env-value-0'), 'k1');
    expect(tester.widget<TextField>(k('tool-env-value-0')).obscureText, isTrue);
    await tap(tester, k('tool-test'));
    expect(h.tools.tested, isEmpty, reason: '没确认就不运行');
    expect(find.text('试连会真的运行这个程序，先勾上面那一条'), findsOneWidget);
    await tap(tester, k('tool-trust'));

    // 确认过又换了程序：要再确认一次。
    await tester.enterText(k('tool-args'), '-y\nnotes-mcp@2');
    await tap(tester, k('tool-test'));
    expect(h.tools.tested, isEmpty);
    await tap(tester, k('tool-trust'));

    h.tools.offers = ['add', 'wipe'];
    expect(enabled(tester, 'tool-save'), isFalse);
    await tap(tester, k('tool-test'));
    expect(h.tools.tested.single.args, ['-y', 'notes-mcp@2']);
    expect(find.text('连上过，它有 2 个工具'), findsOneWidget);
    // 默认只给声明过的岗位和工具；声明了却没有的标出来。
    expect(picked(tester, 'tool-role-macro'), isTrue);
    expect(picked(tester, 'tool-pick-add'), isTrue);
    expect(picked(tester, 'tool-pick-wipe'), isFalse);
    expect(find.textContaining('包里要的 find，这个工具里没有'), findsOneWidget);

    final starts = kernel.starts;
    await tap(tester, k('tool-save'));
    expect(k('tool-save'), findsNothing);
    expect(kernel.starts, starts + 1);
    final tool = h.localTools['notes']!;
    expect((tool.roles.single, tool.tools.single, tool.env['API_KEY']), ('macro', 'add', 'k1'));
    expect(find.textContaining('k1'), findsNothing);
    await h.stop(tester);
  });

  testWidgets('自己加一个远程的：连不上写原因；能停下；连上后全部工具选上，岗位要自己选', (tester) async {
    final (h, _) = await open(tester);
    expect(find.text('还没有接工具。'), findsOneWidget);
    await tap(tester, k('add-tool'));
    await tap(tester, k('tool-test'));
    expect(h.tools.tested, isEmpty);
    expect(find.byKey(const ValueKey('tool-error')), findsOneWidget);
    await tester.enterText(k('tool-id'), 'web');
    await tester.enterText(k('tool-url'), 'http://example.com/mcp');
    await tap(tester, k('tool-test'));
    expect(find.textContaining('要用 https 地址'), findsOneWidget);

    await tester.enterText(k('tool-url'), 'https://example.com/mcp');
    await tester.enterText(k('tool-token'), 'bad');
    h.tools.testError = const HostHttpError('令牌不对');
    await tap(tester, k('tool-test'));
    expect(find.text('令牌不对'), findsOneWidget);
    expect(enabled(tester, 'tool-save'), isFalse);

    h.tools
      ..testError = null
      ..gate = Completer();
    await tester.ensureVisible(k('tool-test'));
    await tester.tap(k('tool-test'));
    await tester.pump();
    expect(enabled(tester, 'tool-test'), isFalse);
    await tester.tap(k('tool-test-stop'));
    await tester.pumpAndSettle();
    expect(h.tools.testCancelled, isTrue);
    expect(k('tool-error'), findsNothing);

    h.tools
      ..gate = null
      ..offers = ['search', 'open'];
    await tap(tester, k('tool-test'));
    expect(picked(tester, 'tool-pick-search') && picked(tester, 'tool-pick-open'), isTrue);
    expect(enabled(tester, 'tool-save'), isFalse, reason: '还没选岗位');
    await tap(tester, k('tool-role-macro'));
    expect(enabled(tester, 'tool-save'), isTrue);
    // 又改了地址：要重新试连。
    await tester.enterText(k('tool-url'), 'https://example.com/other');
    await tester.pump();
    expect(enabled(tester, 'tool-save'), isFalse);
    await h.stop(tester);
  });

  testWidgets('试连到一半关掉窗口：断开，不报错', (tester) async {
    final (h, _) = await open(tester);
    await tap(tester, k('add-tool'));
    await tester.enterText(k('tool-id'), 'web');
    await tester.enterText(k('tool-url'), 'https://example.com/mcp');
    h.tools.gate = Completer();
    await tester.tap(k('tool-test'));
    await tester.pump();
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(h.tools.testCancelled, isTrue);
    await h.stop(tester);
  });

  testWidgets('接上了但没给够：点“给它们用”补上，不用再试连；地址里的 key 不显示', (tester) async {
    final (h, _) = await open(
      tester,
      servers: [server('connected')],
      needs: [
        need(missing: ['find']),
      ],
      tool: saved,
    );
    expect(find.text('已经接上了，但没给它们：find'), findsOneWidget);
    expect(find.text('a.example.com'), findsOneWidget);
    expect(find.textContaining('in-url'), findsNothing);
    await tap(tester, k('connect-notes'));
    expect(find.text('已经存过，不改就留空'), findsOneWidget);
    expect(picked(tester, 'tool-pick-find'), isTrue);
    expect(picked(tester, 'tool-pick-wipe'), isFalse);
    await tap(tester, k('tool-save'));
    expect(h.tools.tested, isEmpty);
    expect(h.localTools['notes']!.tools, ['add', 'find']);
    expect(h.localTools['notes']!.token, 't0k');
    await h.stop(tester);
  });

  testWidgets('改成另一台主机：以前的令牌不跟着走', (tester) async {
    final (h, _) = await open(tester, servers: [server('connected')], tool: saved);
    await tap(tester, k('edit-tool-notes'));
    expect(enabled(tester, 'tool-save'), isFalse, reason: '什么都没改');
    await tester.enterText(k('tool-url'), 'https://b.example.com/mcp');
    h.tools.offers = ['add'];
    await tap(tester, k('tool-test'));
    expect(h.tools.tested.single.token, isEmpty);
    await h.stop(tester);
  });

  testWidgets('存好后内核重启得慢：设置窗口不关，起来以后接着显示连上没有；停掉内核才回到启动页', (tester) async {
    final (h, kernel) = await open(tester, servers: [server('connected')], tool: saved);
    await tap(tester, k('edit-tool-notes'));
    await tap(tester, k('tool-pick-find'));
    kernel
      ..instant = false
      ..stopGate = Completer();
    await tester.tap(k('tool-save'));
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining('等内核启动', findRichText: true), findsOneWidget);
    kernel.stopGate!.complete();
    await tester.pump(const Duration(seconds: 1));
    expect(k('tool-notes'), findsOneWidget);
    h.tools.viewJson = {
      'servers': [server('connecting')],
      'needs': <Object>[],
    };
    kernel.go(KernelState.running);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.textContaining('正在连…', findRichText: true), findsOneWidget);
    h.tools.viewJson = {
      'servers': [server('connected')],
      'needs': <Object>[],
    };
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    expect(find.textContaining('连上了', findRichText: true), findsOneWidget);

    await kernel.stop();
    await tester.pumpAndSettle();
    expect(k('tool-notes'), findsNothing);
    expect(find.text('本机内核没在运行'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('没连上的写原因，过一会儿再问；ip.yaml 里的只能看；删掉要确认', (tester) async {
    final (h, kernel) = await open(
      tester,
      servers: [
        server('retrying', error: '连不上服务器'),
        {...server('connected', app: false), 'id': 'yaml'},
      ],
      tool: saved,
    );
    expect(find.textContaining('没连上，过一会儿再试', findRichText: true), findsOneWidget);
    expect(find.text('连不上服务器'), findsOneWidget);
    expect(find.text('写在 ip.yaml 里，要改就改那个文件'), findsOneWidget);
    expect(k('edit-tool-yaml'), findsNothing);
    h.tools.viewJson = {
      'servers': [server('connected')],
      'needs': <Object>[],
    };
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(find.textContaining('连上了', findRichText: true), findsOneWidget);
    final asked = h.tools.views;
    await tester.pump(const Duration(seconds: 10));
    expect(h.tools.views, asked, reason: '都有结果了就不再问');

    await tap(tester, k('remove-tool-notes'));
    await tap(tester, find.text('取消').last);
    expect(h.localTools['notes'], isNotNull);
    await tap(tester, k('remove-tool-notes'));
    final starts = kernel.starts;
    await tap(tester, k('remove-tool-confirm'));
    expect(h.localTools['notes'], isNull);
    expect(kernel.starts, starts + 1);
    await h.stop(tester);
  });

  testWidgets('安全存储用不了：不存明文，人可以选这次先用', (tester) async {
    final (h, kernel) = await open(tester, toolStore: BrokenStore());
    expect(find.textContaining('以前接的工具这次用不了'), findsNothing, reason: '假内核不来取环境变量');
    await tap(tester, k('add-tool'));
    await tester.enterText(k('tool-id'), 'web');
    await tester.enterText(k('tool-url'), 'https://example.com/mcp');
    h.tools.offers = ['search'];
    await tap(tester, k('tool-test'));
    await tap(tester, k('tool-role-macro'));
    final starts = kernel.starts;
    await tap(tester, k('tool-save'));
    expect(find.textContaining('没有存'), findsOneWidget);
    expect(kernel.starts, starts);
    await tap(tester, k('tool-once'));
    expect(h.localTools['web'], isNotNull);
    expect(kernel.starts, starts + 1);
    expect(h.secrets.values, isNot(contains('local.tools')));
    await h.stop(tester);
  });

  testWidgets('岗位页标出缺什么，点进去就是“工具”页', (tester) async {
    final (h, _) = await open(tester, needs: [need()], page: false);
    await h.openPanel(tester, '岗位');
    expect(find.text('缺工具：notes'), findsWidgets);
    await tap(tester, k('missing-tools-macro').first);
    expect(k('connect-notes'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('连别的主机时没有“工具”页，也不问', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 900));
    await h.openSettings(tester);
    expect(find.text('工具'), findsNothing);
    expect(h.tools.views, 0);
    await h.stop(tester);
  });
}
