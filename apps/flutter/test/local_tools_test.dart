// 用户接的 MCP 服务器：填的内容怎么整理、怎么存、怎么交给内核；和“工具”接口的客户端（连本机起的真 HTTP 服务，回的内容是写死的）。

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/host.dart';
import 'package:ip_app/src/host_http.dart';
import 'package:ip_app/src/local_tools.dart';
import 'package:ip_app/src/storage.dart';
import 'package:ip_app/src/tool_client.dart';

import 'onboarding_test.dart' show BrokenStore, LockedStore;

const _remote = LocalTool(
  id: 'macro',
  url: 'https://a.example.com/mcp',
  token: 't0k',
  roles: ['researcher'],
  tools: ['gdp'],
  listed: ['gdp', 'cpi'],
);
const _program = LocalTool(
  id: 'notes',
  command: 'npx',
  args: ['-y', 'notes-mcp'],
  env: {'API_KEY': 'k1', 'REGION': 'cn'},
  roles: ['writer'],
  tools: ['add'],
  listed: ['add'],
);

void main() {
  String why(LocalTool Function() f) {
    try {
      f();
    } on FormatException catch (e) {
      return e.message;
    }
    return '';
  }

  test('地址：补上 https；http 只能连本机；令牌里不能有空格', () {
    LocalTool at(String url, [String token = '']) => LocalTool.parse(id: 'a', remote: true, url: url, token: token);
    expect(at(' example.com/mcp ', ' t ').url, 'https://example.com/mcp');
    expect(at('example.com', ' t ').token, 't');
    expect(at('http://127.0.0.1:8000/mcp').url, 'http://127.0.0.1:8000/mcp');
    expect(why(() => at('http://example.com/mcp')), contains('https'));
    expect(why(() => at('http://localhost.example.com/mcp')), contains('https'));
    expect(why(() => at('')), contains('请填地址'));
    for (final bad in ['ftp://a.com', 'https://u:p@a.com', 'https://', 'https://a.com/#x']) {
      expect(why(() => at(bad)), contains('地址要像'), reason: bad);
    }
    expect(why(() => at('https://a.com', 'a b')), contains('空格'));
  });

  test('名字和内核的规则一样', () {
    for (final bad in ['', '工具', 'a b', 'a__b', 'a' * 25]) {
      expect(
        why(() => LocalTool.parse(id: bad, remote: true, url: 'https://a.com')),
        contains('名字'),
        reason: bad,
      );
    }
  });

  test('本机程序：参数一行一个，整行命令粘进来时提醒，环境变量要有名有值', () {
    LocalTool run(String command, {String args = '', List<(String, String)> env = const []}) =>
        LocalTool.parse(id: 'a', remote: false, command: command, args: args, env: env);
    final t = run('npx', args: '-y\r\n\n  some mcp \n', env: [('KEY', 'v'), ('', '')]);
    expect(t.args, ['-y', 'some mcp']);
    expect(t.env, {'KEY': 'v'});
    expect(run(r'C:\Program Files\nodejs\npx.cmd').command, r'C:\Program Files\nodejs\npx.cmd');
    expect(why(() => run('npx -y some-mcp')), contains('只写程序名'));
    expect(why(() => run(' ')), contains('请填命令'));
    expect(why(() => run('npx', env: [('KEY', '')])), contains('KEY'));
    expect(why(() => run('npx', env: [('A-B', 'v')])), contains('环境变量'));
    expect(why(() => run('npx', env: [('A', '1'), ('A', '2')])), contains('两次'));
  });

  test('换了主机不沿用以前的令牌', () {
    expect(keptToken(_remote, 'https://a.example.com/v2/mcp'), 't0k');
    expect(keptToken(_remote, 'https://b.example.com/mcp'), '');
    expect(keptToken(_remote, 'http://a.example.com/mcp'), '');
    expect(keptToken(_remote, '不是地址'), '');
    expect(keptToken(null, 'https://a.example.com/mcp'), '');
  });

  test('交给内核：密钥只在单独的环境变量里，接法里只有变量名', () async {
    final tools = LocalTools(MemorySecretStore());
    expect(await tools.environment(), isEmpty);
    await tools.put(_remote);
    await tools.put(_program);
    final env = await tools.environment();
    expect(jsonDecode(env['OPENIP_TOOLS']!), {
      'macro': {
        'url': 'https://a.example.com/mcp',
        'bearer_token_env': 'OPENIP_TOOL_0',
        'roles': ['researcher'],
        'tools': ['gdp'],
      },
      'notes': {
        'command': 'npx',
        'args': ['-y', 'notes-mcp'],
        'env_from': {'API_KEY': 'OPENIP_TOOL_1_0', 'REGION': 'OPENIP_TOOL_1_1'},
        'roles': ['writer'],
        'tools': ['add'],
      },
    });
    expect(env..remove('OPENIP_TOOLS'), {'OPENIP_TOOL_0': 't0k', 'OPENIP_TOOL_1_0': 'k1', 'OPENIP_TOOL_1_1': 'cn'});
  });

  test('存了再读回来；改一个留着次序；删掉连令牌一起没了', () async {
    final store = MemorySecretStore();
    final a = LocalTools(store);
    await a.put(_remote);
    await a.put(_program);
    await a.put(_remote.grant(roles: ['writer'], tools: ['cpi'], listed: ['gdp', 'cpi']));

    final b = LocalTools(store);
    await b.environment();
    expect([for (final t in b.list) t.id], ['macro', 'notes']);
    expect(b['macro']!.roles, ['writer']);
    expect(b['macro']!.sameConnection(_remote), isTrue);
    expect(b['notes']!.sameConnection(_program), isTrue);
    await b.remove('macro');
    expect(store.values['local.tools'], isNot(contains('t0k')));
  });

  test('安全存储坏了：员工照样能启动，写明原因；存不进去时什么都不变；“这次先用”只在内存里', () async {
    final tools = LocalTools(BrokenStore());
    expect(await tools.environment(), isEmpty);
    expect(tools.note, contains('以前接的工具这次用不了'));
    await expectLater(tools.put(_remote), throwsStateError);
    expect(tools.list, isEmpty);
    await tools.put(_remote, once: true);
    expect((await tools.environment())['OPENIP_TOOL_0'], 't0k');
    expect(tools.note, isNull);
  });

  test('启动时锁着、后来解开了：加新的不会盖掉以前存的', () async {
    final store = LockedStore()..locked = false;
    await LocalTools(store).put(_remote);
    store.locked = true;
    final tools = LocalTools(store);
    expect(await tools.environment(), isEmpty);
    store.locked = false;
    await tools.put(_program);
    expect([for (final t in tools.list) t.id], ['macro', 'notes']);
  });

  test('存的内容坏了：不抛错，写明要重新接', () async {
    final tools = LocalTools(MemorySecretStore()..values['local.tools'] = '{坏的');
    expect(await tools.environment(), isEmpty);
    expect(tools.note, contains('重新接'));
  });

  group('“工具”接口', () {
    late HttpServer server;
    late ToolClient client;
    final seen = <(String, String, String?, String)>[];
    late (int, Object?) reply;

    setUp(() async {
      seen.clear();
      server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      server.listen((req) async {
        final body = await utf8.decodeStream(req);
        seen.add((req.method, req.uri.path, req.headers.value('authorization'), body));
        final (status, out) = reply;
        if (out == null) return;
        req.response.statusCode = status;
        req.response.write(out is String ? out : jsonEncode(out));
        await req.response.close();
      });
      client = ToolClient(HostAddress.parse('http://127.0.0.1:${server.port}'), 'app');
    });
    tearDown(() => server.close(force: true));

    test('试连把接法和密钥分开传，回工具的名字', () async {
      reply = (
        200,
        {
          'tools': [
            {'name': 'add', 'description': '记一条'},
          ],
        },
      );
      expect((await client.test(_program)).single.name, 'add');
      final (method, path, auth, body) = seen.single;
      expect((method, path, auth), ('POST', '/tools/test', 'Bearer app'));
      expect(jsonDecode(body), {
        'id': 'notes',
        'server': {
          'command': 'npx',
          'args': ['-y', 'notes-mcp'],
          'env_from': {'API_KEY': 'T_0', 'REGION': 'T_1'},
        },
        'secrets': {'T_0': 'k1', 'T_1': 'cn'},
      });
    });

    test('没连上时显示内核写的原因；老内核没有这个接口时也不崩', () async {
      Matcher says(String text) => throwsA(isA<HostHttpError>().having((e) => e.message, 'message', contains(text)));
      reply = (400, {'error': '令牌不对'});
      await expectLater(client.test(_remote), says('令牌不对'));
      reply = (404, 'Not Found');
      await expectLater(client.view(), says('404'));
      final tools = LocalTools(MemorySecretStore());
      await tools.refresh(client);
      expect(tools.view, isNull);
    });

    test('停下：马上断开，不等回复', () async {
      reply = (200, null);
      final stop = Completer<void>();
      final result = expectLater(client.test(_remote, cancel: stop.future), throwsA(isA<HostHttpError>()));
      while (seen.isEmpty) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      stop.complete();
      await result.timeout(const Duration(seconds: 5));
    });
  });
}
