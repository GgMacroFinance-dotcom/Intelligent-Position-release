// 假内核：照 docs/ip/desktop.md 4.1 的约定冒充 `ip desktop`，给“本机”模式的测试用，等真的内核（C3）做好。
// 只有一位员工，不调模型，回复是固定文字。不进安装包。
//
//   dart compile exe -DIP_VERSION=$(tool/package/version.sh) tool/fake_kernel.dart -o ip
//   OPENIP_KERNEL=$PWD/ip tool/personal.sh run -d linux
//
// 环境变量 FAKE_KERNEL 让它出各种毛病：
//   error        没就绪，写一行 {"error":"model_key_missing",…} 后以非零退出
//   garbage      就绪那一行不是 JSON
//   protocol     说自己是另一个协议版本
//   version      说自己是另一个版本
//   silent       一直不说话
//   crash        每次就绪 200 毫秒后崩溃
//   crash_once   只有第一次崩溃（靠数据目录里的记号文件认）
//   stubborn     关了标准输入也不退
//   empty        还没有岗位和员工（没导入 I.P. 包），能在线新建，只记在内存里
//
// App 选的模型（环境变量 OPENIP_MODEL，desktop.md 4.1）写在岗位的模型上；说了有 key 却没给时按约定报 model_key_missing。

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:ip_app/src/product.dart';

typedef Json = Map<String, Object?>;

const protocol = 1;
final mode = Platform.environment['FAKE_KERNEL'] ?? '';
final version = mode == 'version' ? '0.0.0-fake' : kAppVersion;

/// `<端点>/<模型>`；没给 OPENIP_MODEL 时是 fake/fake。
var slot = 'fake/fake';

Future<Never> fail(String code, String message) async {
  stdout.writeln(jsonEncode({'error': code, 'message': message}));
  await stdout.flush();
  exit(1);
}

Future<void> main(List<String> args) async {
  if (args.length != 3 || args[0] != 'desktop' || args[1] != '--home') {
    stderr.writeln('用法：desktop --home <数据目录>');
    exit(2);
  }
  final home = Directory(args[2]);
  await home.create(recursive: true);
  stderr.writeln('假内核启动，数据目录 ${home.path}');

  // 只开一份。
  final lock = await File('${home.path}/lock').open(mode: FileMode.append);
  try {
    await lock.lock();
  } on FileSystemException {
    await fail('home_locked', '数据目录被占用');
  }

  switch (mode) {
    case 'error':
      await fail('model_key_missing', '没有模型 key');
    case 'garbage':
      stdout.writeln('hello');
      await stdout.flush();
    case 'silent':
      break;
    default:
      if (Platform.environment['OPENIP_MODEL'] case final text?) {
        final m = jsonDecode(text) as Json;
        slot = '${m['endpoint']}/${m['model']}';
        final keyEnv = m['api_key_env'];
        if (keyEnv != null && (Platform.environment[keyEnv] ?? '').isEmpty) {
          await fail('model_key_missing', '没有模型 key');
        }
      }
      await serve(home.path);
  }

  // 约定的退出方式：父进程关掉标准输入，或者父进程没了、管道断开。
  await stdin.drain<void>();
  if (mode == 'stubborn') await Completer<void>().future;
  stderr.writeln('标准输入关了，退出');
  exit(0);
}

Future<void> serve(String home) async {
  final random = Random.secure();
  final token = [for (var i = 0; i < 32; i++) random.nextInt(256).toRadixString(16).padLeft(2, '0')].join();
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  server.listen((req) => unawaited(handle(req, token)));
  stdout.writeln(
    jsonEncode({
      'ready': 1,
      'port': server.port,
      'token': token,
      'version': version,
      'protocol': mode == 'protocol' ? protocol + 1 : protocol,
    }),
  );
  await stdout.flush();
  final crashed = File('$home/crashed');
  if (mode == 'crash' || (mode == 'crash_once' && !crashed.existsSync())) {
    crashed.writeAsStringSync('');
    Timer(const Duration(milliseconds: 200), () {
      stderr.writeln('假装崩溃');
      exit(3);
    });
  }
}

Future<void> handle(HttpRequest req, String token) async {
  if (req.uri.path == '/healthz') {
    req.response.write(jsonEncode({'status': 'ok', 'version': version}));
    await req.response.close();
    return;
  }
  if (req.uri.path != '/ws' || req.headers.value('authorization') != 'Bearer $token') {
    req.response.statusCode = req.uri.path == '/ws' ? HttpStatus.unauthorized : HttpStatus.notFound;
    await req.response.close();
    return;
  }
  Session(await WebSocketTransformer.upgrade(req)).run();
}

/// 一条 `/ws` 连接。对话只在内存里，断了就没了。
class Session {
  Session(this.ws);

  final WebSocket ws;
  int seq = 0;
  final messages = <Json>[];

  final roles = <Json>[
    if (mode != 'empty')
      {
        'id': 'lead',
        'name': '假岗位',
        'description': '假内核里唯一的岗位',
        'model': {'default': slot, 'escalate': null},
        'budget_per_day_usd': null,
        'coordinator': true,
      },
  ];
  final agents = <Json>[
    if (mode != 'empty') {'id': 'demo-1', 'role': 'lead', 'name': '假员工'},
  ];

  void run() {
    push({'type': 'hello', 'protocol': protocol, 'epoch': '$pid', 'seq': 0, 'resumed': false});
    ws.listen((data) {
      final req = jsonDecode(data as String) as Json;
      try {
        push({'type': 'reply', 'id': req['id'], 'ok': true, 'data': reply(req)});
      } on UnsupportedError catch (e) {
        push({'type': 'reply', 'id': req['id'], 'ok': false, 'error': '${e.message}'});
      }
    });
  }

  void push(Json frame) => ws.add(jsonEncode(frame));

  void event(Json e) => push({'type': 'event', 'seq': ++seq, 'event': e});

  Json message(Json author, String text) {
    final m = <String, Object?>{
      'id': 'm${messages.length + 1}',
      'thread_id': 't1',
      'at_ms': DateTime.now().millisecondsSinceEpoch,
      'author': author,
      'body': {'kind': 'text', 'text': text},
    };
    messages.add(m);
    return m;
  }

  Object? reply(Json req) {
    switch (req['type']) {
      case 'who_am_i':
        return {'device': null, 'scope': 'admin'};
      case 'list_roles':
        return roles;
      case 'list_agents':
        return agents;
      case 'create_role':
        roles.add(req['role'] as Json);
        return roles.last;
      case 'create_agent':
        agents.add({
          for (final k in ['role', 'name', 'celestial_style']) k: req[k],
          'id': req['agent_id'],
        });
        return agents.last;
      case 'list_threads':
        return [
          if (messages.isNotEmpty)
            {
              'thread_id': 't1',
              'last_at_ms': messages.last['at_ms'],
              'message_count': messages.length,
              'preview': 'hi',
            },
        ];
      case 'list_rules':
        return {
          'spec': {'rules': <Object>[]},
          'from_console': false,
        };
      case 'spend_today':
        return {
          'date': '2026-01-01',
          'roles': <String, Object>{},
          'routing_usd': 0,
          'tokens': <String, Object>{},
          'routing_tokens': usage,
        };
      case 'list_approvals' ||
          'list_memory_off_threads' ||
          'list_tasks' ||
          'list_reports' ||
          'list_schedules' ||
          'list_orbit_pins' ||
          'list_agent_importance' ||
          'list_paused_agents' ||
          'list_resource_contention' ||
          'list_model_slots':
        return <Object>[];
      case 'history':
        return messages;
      case 'presence':
        return null;
      case 'send':
        final m = message({'kind': 'human', 'name': '我'}, req['text'] as String);
        unawaited(answer(req['text'] as String));
        return {
          'message': m,
          'agent_id': 'demo-1',
          'decision': {'kind': 'direct'},
          'approval_id': null,
        };
      default:
        throw UnsupportedError('假内核不认 ${req['type']}');
    }
  }

  static const usage = {'prompt_tokens': 0, 'completion_tokens': 0, 'cached_tokens': 0, 'cache_write_tokens': 0};

  Future<void> answer(String text) async {
    const who = {'agent_id': 'demo-1', 'thread_id': 't1'};
    await Future<void>.delayed(const Duration(milliseconds: 50));
    event({'type': 'turn_started', ...who});
    final answer = '收到：$text';
    for (final part in [answer.substring(0, 3), answer.substring(3)]) {
      event({'type': 'delta', ...who, 'text': part});
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    event({
      'type': 'message',
      'message': message({'kind': 'agent', 'agent_id': 'demo-1'}, answer),
    });
    event({'type': 'turn_finished', ...who, 'steps': 1, 'usage': usage, 'cost_usd': 0, 'elapsed_ms': 150});
  }
}
