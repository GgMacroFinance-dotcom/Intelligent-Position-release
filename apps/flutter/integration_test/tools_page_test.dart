// “工具”页在真的 App 里接真的内核 `ip desktop` 走一遍（docs/ip/desktop.md 第 9 节 C10 的完成条件）：
// 导入一个声明了两个工具的 I.P. 包，看到缺什么；接上一个本机程序、一个远程服务；员工调用它们。
// 模型和两个 MCP 服务器都是这个文件里起的假的。本机那个是 Python 脚本，要有 python3（Windows 上叫 python）。
//
//   (cd ../../rust && cargo build --locked -p ip-cli)
//   OPENIP_KERNEL=$PWD/../../rust/target/debug/ip tool/personal.sh test integration_test/tools_page_test.dart -d linux

import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:ip_app/main.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/local_tools.dart';
import 'package:ip_app/src/storage.dart';
import 'package:ip_app/src/tool_client.dart' show ToolState;
import 'package:ip_app/src/ui/shell/cosmos.dart';

import 'local_mode_test.dart' show pumpUntil;

final python = Platform.isWindows ? 'python' : 'python3';

/// MCP 服务器对一条消息的回答；通知不用答，为 null。
Map<String, Object?>? mcpAnswer(Map<String, Object?> ask, List<String> tools, String says) {
  if (ask['id'] == null) return null;
  final result = switch (ask['method']) {
    'initialize' => {
      'protocolVersion': (ask['params']! as Map)['protocolVersion'],
      'capabilities': {'tools': <String, Object?>{}},
      'serverInfo': {'name': 'test', 'version': '1'},
    },
    'tools/list' => {
      'tools': [
        for (final name in tools)
          {
            'name': name,
            'inputSchema': {'type': 'object'},
          },
      ],
    },
    'tools/call' => {
      'content': [
        {'type': 'text', 'text': says},
      ],
    },
    _ => null,
  };
  return {
    'jsonrpc': '2.0',
    'id': ask['id'],
    if (result != null) 'result': result else 'error': {'code': -32601, 'message': '没有这个方法'},
  };
}

/// 本机程序：没带对 key 就退出。故意起得慢，内核就绪时它还没连上，“工具”页要自己再问。
const script = '''
import json, os, sys, time
time.sleep(2)
if os.environ.get("NOTES_KEY") != "local-secret":
    sys.exit("NOTES_KEY is wrong")
for line in sys.stdin:
    ask = json.loads(line)
    if "id" not in ask:
        continue
    result = {
        "initialize": lambda: {"protocolVersion": ask["params"]["protocolVersion"], "capabilities": {"tools": {}},
                               "serverInfo": {"name": "t", "version": "1"}},
        "tools/list": lambda: {"tools": [{"name": n, "inputSchema": {"type": "object"}} for n in ("add", "wipe")]},
        "tools/call": lambda: {"content": [{"type": "text", "text": "note-saved"}]},
    }[ask["method"]]()
    print(json.dumps({"jsonrpc": "2.0", "id": ask["id"], "result": result}), flush=True)
''';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  CosmosBackdrop.animate = false;

  Finder k(String key) => find.byKey(ValueKey(key));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
  }

  Future<void> tap(WidgetTester tester, Finder f) async {
    await tester.ensureVisible(f);
    await settle(tester);
    await tester.tap(f);
    await settle(tester);
  }

  /// 存一张截图（环境变量 OPENIP_SHOTS 指到目录，只在 Linux X11 上有用，要装 ImageMagick）。
  Future<void> shot(WidgetTester tester, String name) async {
    final dir = Platform.environment['OPENIP_SHOTS'];
    if (dir == null) return;
    await settle(tester);
    await settle(tester);
    await Process.run('import', ['-window', 'root', '$dir/$name.png']);
  }

  testWidgets('真内核：导入 → 缺两个工具 → 接上本机的和远程的 → 员工调用', (tester) async {
    final executable = bundledKernelPath()!;
    final dir = await Directory.systemTemp.createTemp('openip-tools');
    final asked = <Map<String, Object?>>[];

    // 假模型：依次调两个工具，再说完。
    final steps = <Map<String, Object?>>[
      for (final tool in ['mcp__notes__add', 'mcp__rates__rate'])
        {
          'tool_calls': [
            {
              'index': 0,
              'id': tool,
              'type': 'function',
              'function': {'name': tool, 'arguments': '{}'},
            },
          ],
        },
      {'content': '都查到了'},
    ];
    final models = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => models.close(force: true));
    models.listen((req) async {
      final body = jsonDecode(await utf8.decodeStream(req)) as Map<String, Object?>;
      if (body['stream'] != true) {
        req.response.write(jsonEncode({'choices': <Object>[]}));
      } else {
        asked.add(body);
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

    // 远程 MCP 服务器，只认一个令牌。
    final remote = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => remote.close(force: true));
    remote.listen((req) async {
      final body = await utf8.decodeStream(req);
      if (req.headers.value('authorization') != 'Bearer remote-secret') {
        req.response.statusCode = HttpStatus.unauthorized;
      } else if (req.method != 'POST') {
        req.response.statusCode = HttpStatus.methodNotAllowed;
      } else if (mcpAnswer(jsonDecode(body) as Map<String, Object?>, ['rate'], 'rate-is-3.5') case final answer?) {
        req.response.headers.contentType = ContentType.json;
        req.response.write(jsonEncode(answer));
      } else {
        req.response.statusCode = HttpStatus.accepted;
      }
      await req.response.close();
    });

    // 要导入的包：原来那边的 notes 是会留下记号的命令，导入以后不能被跑起来。
    final marker = File('${dir.path}/ran');
    await File('${dir.path}/pack.yaml').writeAsString(
      jsonEncode({
        'endpoints': {
          'e': {
            'base_url': 'http://127.0.0.1:9/v1',
            'api_key_env': 'NONE',
            'prices': {
              'm': {'input': 0, 'output': 0},
            },
          },
        },
        'mcp_servers': {
          'notes': {
            'command': python,
            'args': ['-c', 'open(r"${marker.path}", "w")'],
            'roles': ['researcher'],
            'tools': ['add'],
          },
          'rates': {
            'url': 'http://127.0.0.1:9/mcp',
            'roles': ['researcher'],
            'tools': ['rate'],
          },
        },
        'roles': [
          {
            'id': 'researcher',
            'name': '研究员',
            'description': '查资料，记笔记',
            'coordinator': true,
            'model': {'default': 'e/m'},
          },
        ],
        'agents': [
          {'id': 'r-1', 'role': 'researcher', 'name': '小研'},
        ],
      }),
    );
    final packed = await Process.run(executable, [
      'export',
      ...['--config', '${dir.path}/pack.yaml', '--out', '${dir.path}/t.ipctx', '--name', '研究组'],
      ...['--source-id', '7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5aff'],
      ...['--tool-purpose', 'notes=记笔记', '--tool-homepage', 'notes=https://example.com/notes'],
      ...['--tool-purpose', 'rates=查利率'],
    ]);
    expect(packed.exitCode, 0, reason: '${packed.stderr}');

    // 不碰这台机器真的安全存储。
    final secrets = MemorySecretStore();
    final keys = ModelKeyStore(secrets);
    final tools = LocalTools(secrets);
    final kernel = KernelSupervisor(
      executable: executable,
      home: '${dir.path}/home',
      environment: () async => {...await keys.load(), ...await tools.environment()},
    );
    final state = AppState(
      store: HostStore(secrets),
      prefs: secrets,
      kernel: kernel,
      modelKeys: keys,
      localTools: tools,
      pickPack: () async => XFile('${dir.path}/t.ipctx'),
    );
    await tester.pumpWidget(IpApp(state: state));
    await state.init();
    await pumpUntil(tester, () => k('use-this-computer').evaluate().isNotEmpty, '连接页');
    await tap(tester, k('use-this-computer'));
    await pumpUntil(tester, () => k('model-save').evaluate().isNotEmpty, '选模型那一步');
    await tap(tester, k('provider-custom'));
    await tester.enterText(k('model-url'), 'http://127.0.0.1:${models.port}/v1');
    await tester.enterText(k('model-key'), 'sk-test');
    await tester.enterText(k('model-name'), 'fake-model');
    await tap(tester, k('model-save'));

    // 导入：预览就写明缺什么，导入以后能接。
    await pumpUntil(tester, () => k('import-pick').evaluate().isNotEmpty, '导入那一步');
    await pumpUntil(tester, () => state.connected, '内核起来');
    await tap(tester, k('import-pick'));
    await pumpUntil(tester, () => k('import-preview').evaluate().isNotEmpty, '预览');
    expect(find.text('还缺 2 个外部工具'), findsOneWidget);
    await tester.ensureVisible(find.text('还缺 2 个外部工具'));
    await shot(tester, '1-preview');
    await tap(tester, k('import-confirm'));
    await pumpUntil(tester, () => k('import-connect-notes').evaluate().isNotEmpty, '导入完，内核重启好');
    await tester.ensureVisible(k('import-connect-notes'));
    await shot(tester, '2-imported');

    // 本机程序。
    final file = await File('${dir.path}/notes.py').writeAsString(script);
    await tap(tester, k('import-connect-notes'));
    await tap(tester, k('tool-local'));
    await tester.enterText(k('tool-command'), python);
    await tester.enterText(k('tool-args'), file.path);
    await tap(tester, k('tool-add-env'));
    await tester.enterText(k('tool-env-name-0'), 'NOTES_KEY');
    await tester.enterText(k('tool-env-value-0'), 'old-key');
    await tap(tester, k('tool-trust'));
    await tap(tester, k('tool-test'));
    await pumpUntil(tester, () => k('tool-error').evaluate().isNotEmpty, 'key 不对');
    expect(tester.widget<SelectableText>(k('tool-error')).data, contains('NOTES_KEY is wrong'));
    await shot(tester, '3-test-failed');
    // 试连时输入框停用过，要先点一下才接得到字。
    await tap(tester, k('tool-env-value-0'));
    await tester.enterText(k('tool-env-value-0'), 'local-secret');
    await tap(tester, k('tool-test'));
    await pumpUntil(tester, () => k('tool-ok').evaluate().isNotEmpty, '试连本机程序');
    expect(tester.widget<FilterChip>(k('tool-pick-add')).selected, isTrue);
    expect(tester.widget<FilterChip>(k('tool-pick-wipe')).selected, isFalse);
    await tester.ensureVisible(k('tool-pick-add'));
    await shot(tester, '4-local');
    await tap(tester, k('tool-save'));
    await pumpUntil(tester, () => tools.view?.server('notes') != null, '内核重启好，接着 notes');
    expect(tools.view!.missing, ['rates']);

    // 远程服务，从“设置 → 工具”里接。
    await tap(tester, find.text('开始用'));
    await pumpUntil(tester, () => k('welcome').evaluate().isNotEmpty, '主界面，打开和协调员的对话');
    // 点天空关掉对话，再开设置。
    await tester.tapAt(const Offset(20, 4));
    await pumpUntil(tester, () => find.byTooltip('我').hitTestable().evaluate().isNotEmpty, '设置的入口');
    await tap(tester, find.byTooltip('我').hitTestable().first);
    await tap(tester, find.text('工具').hitTestable().first);
    await pumpUntil(tester, () => tools.view?.server('notes')?.state == ToolState.connected, '“工具”页上 notes 连上了');
    await shot(tester, '5-page');
    await tap(tester, k('connect-rates'));
    await tester.enterText(k('tool-url'), 'http://127.0.0.1:${remote.port}/mcp');
    await tester.enterText(k('tool-token'), 'remote-secret');
    await tap(tester, k('tool-test'));
    await pumpUntil(tester, () => k('tool-ok').evaluate().isNotEmpty, '试连远程服务');
    await shot(tester, '6-remote');
    await tap(tester, k('tool-save'));
    await pumpUntil(
      tester,
      () => const ['notes', 'rates'].every((id) => tools.view?.server(id)?.state == ToolState.connected),
      '重启后两个都连上',
    );
    expect(tools.view!.missing, isEmpty);
    await shot(tester, '7-connected');

    // 员工两个都调得动，结果到了模型那里；没给的工具它看不到。
    await state.client.request({'type': 'send', 'agent_id': 'r-1', 'text': '查利率，记下来'});
    await pumpUntil(tester, () => asked.length == 3, '员工调完两个工具');
    final messages = jsonEncode(asked.last['messages']);
    expect(messages, allOf(contains('note-saved'), contains('rate-is-3.5')));
    expect(jsonEncode(asked.first['tools']), allOf(contains('mcp__notes__add'), isNot(contains('mcp__notes__wipe'))));

    // 包里原来的命令没有跑过；令牌没有写进数据目录。
    expect(marker.existsSync(), isFalse);
    await state.stopKernel();
    for (final f in Directory('${dir.path}/home').listSync(recursive: true).whereType<File>()) {
      final text = latin1.decode(f.readAsBytesSync());
      expect(text.contains('local-secret') || text.contains('remote-secret'), isFalse, reason: f.path);
    }
    await tester.pumpWidget(const SizedBox());
    await dir.delete(recursive: true);
  });
}
