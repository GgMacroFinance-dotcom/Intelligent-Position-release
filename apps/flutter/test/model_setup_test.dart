// 本机模式的模型：交给内核的环境变量、地址整理、“试一下”对着真的本机 HTTP 服务怎么发、失败怎么分。

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/desktop/model_setup.dart';

ModelProvider provider(String id) => modelProviders.firstWhere((p) => p.id == id);

void main() {
  test('交给内核的环境变量：key 不进 JSON，读回来一样', () {
    final s = ModelSetup.parse(provider('openai'), model: 'gpt-6-luna', key: ' sk-1 ');
    final env = s.toEnv();
    expect(jsonDecode(env['OPENIP_MODEL']!), {
      'endpoint': 'openai',
      'base_url': 'https://api.openai.com/v1',
      'api': 'responses',
      'model': 'gpt-6-luna',
      'api_key_env': 'OPENAI_API_KEY',
    });
    expect(env['OPENAI_API_KEY'], 'sk-1');
    expect(ModelSetup.fromEnv(env)!.toEnv(), env);
    expect(ModelSetup.fromEnv({}), isNull);
    expect(ModelSetup.fromEnv({'OPENIP_MODEL': '{"endpoint":"没有这家"}'}), isNull);
  });

  test('多端点独立存储凭据，默认端点排第一，旧配置仍可读', () {
    final first = ModelSetup.parse(provider('openai'), model: 'm1', key: 'secret-one');
    final second = ModelSetup.parse(provider('glm'), model: 'm2', key: 'secret-two');
    final env = ModelSetup.catalogueEnv([second, first]);
    expect(env['OPENIP_MODEL'], isNot(contains('secret-')));
    expect(ModelSetup.catalogueFromEnv(env).map((m) => (m.slot, m.key)), [
      ('glm/m2', 'secret-two'),
      ('openai/m1', 'secret-one'),
    ]);
    expect(ModelSetup.catalogueFromEnv(first.toEnv()).single.slot, 'openai/m1');
  });

  test('同一服务商和多个自定义端点各自使用独立端点名与凭据变量', () {
    final o1 = ModelSetup.parse(provider('openai'), endpoint: 'openai', model: 'gpt-6-luna', key: 'k-o1');
    final o2 = ModelSetup.parse(provider('openai'), endpoint: 'openai-2', model: 'gpt-6-mini', key: 'k-o2');
    final o3 = ModelSetup.parse(provider('openai'), endpoint: 'openai_2', model: 'gpt-6-nano', key: 'k-o3');
    final c1 = ModelSetup.parse(
      provider('custom'),
      endpoint: 'deepseek',
      url: 'https://api.deepseek.com/v1',
      model: 'deepseek-chat',
      key: 'k-ds',
    );
    final c2 = ModelSetup.parse(
      provider('custom'),
      endpoint: 'proxy-r',
      url: 'https://proxy.example.com/v1',
      model: 'o3-mini',
      api: responsesApi,
      key: 'k-px',
    );
    expect({o1.keyEnv, o2.keyEnv, o3.keyEnv, c1.keyEnv, c2.keyEnv}, hasLength(5));
    expect(o1.keyEnv, 'OPENAI_API_KEY');
    final env = ModelSetup.catalogueEnv([o1, o2, o3, c1, c2]);
    final loaded = ModelSetup.catalogueFromEnv(env);
    expect(loaded.map((m) => (m.endpoint, m.provider.id, m.api, m.baseUrl, m.model, m.key)), [
      ('openai', 'openai', responsesApi, 'https://api.openai.com/v1', 'gpt-6-luna', 'k-o1'),
      ('openai-2', 'openai', responsesApi, 'https://api.openai.com/v1', 'gpt-6-mini', 'k-o2'),
      ('openai_2', 'openai', responsesApi, 'https://api.openai.com/v1', 'gpt-6-nano', 'k-o3'),
      ('deepseek', 'custom', chatApi, 'https://api.deepseek.com/v1', 'deepseek-chat', 'k-ds'),
      ('proxy-r', 'custom', responsesApi, 'https://proxy.example.com/v1', 'o3-mini', 'k-px'),
    ]);
    expect(ModelSetup.suggestEndpoint(provider('openai'), ['glm']), 'openai');
    expect(ModelSetup.suggestEndpoint(provider('openai'), ['openai']), 'openai-2');
    expect(ModelSetup.suggestEndpoint(provider('openai'), ['openai', 'openai-2']), 'openai-3');
    for (final bad in ['', 'OpenAI', '-bad', 'a/b', 'has space', '端点', 'a' * 33]) {
      expect(() => ModelSetup.parse(provider('glm'), endpoint: bad, model: 'm', key: 'k'), throwsFormatException);
    }
  });

  test('自填地址：补 https、去掉多贴的后半段；乱填的挡住', () {
    String url(String u) => ModelSetup.parse(provider('custom'), url: u, model: 'm').baseUrl;
    expect(url('api.example.com/v1/'), 'https://api.example.com/v1');
    expect(url('https://api.example.com/v1/chat/completions'), 'https://api.example.com/v1');
    for (final bad in ['', 'ftp://a/v1', 'https://u:p@a/v1', 'https://a/v1?key=1', 'https://']) {
      expect(() => url(bad), throwsFormatException, reason: bad);
    }
    expect(() => ModelSetup.parse(provider('glm'), model: 'm', key: 'sk 1'), throwsFormatException);
    expect(() => ModelSetup.parse(provider('ollama'), model: ' '), throwsFormatException);
    expect(urlNeedsTrust('http://gpu-box:8000/v1'), isTrue);
    expect(urlNeedsTrust('http://127.0.0.1:11434/v1'), isFalse);
    expect(urlNeedsTrust('http://'), isFalse);
    expect(urlNeedsTrust('https://a.com/v1'), isFalse);
  });

  test('失败分成 key 不对、余额不足、模型不对、太忙', () {
    ModelProblem? of(int status, Object? body) => classifyReply(status, jsonEncode(body))?.problem;
    Map<String, Object?> err(Object? code, {String? type}) => {
      'error': {'code': code, 'type': type, 'message': 'x'},
    };
    expect(of(200, {'choices': <Object>[]}), isNull);
    expect(of(200, {'output': <Object>[]}), isNull);
    expect(of(200, {'hello': 1}), ModelProblem.notFound);
    // 智谱
    expect(of(401, err('1000')), ModelProblem.key);
    expect(of(429, err('1113')), ModelProblem.balance);
    expect(of(429, err('1302')), ModelProblem.busy);
    expect(of(400, err('1211')), ModelProblem.notFound);
    // OpenAI
    expect(of(401, err('invalid_api_key')), ModelProblem.key);
    expect(of(429, err('credit_balance_exhausted')), ModelProblem.balance);
    expect(of(429, err(null, type: 'insufficient_quota')), ModelProblem.balance);
    expect(of(429, err('project_spend_limit_exceeded')), ModelProblem.balance);
    expect(of(429, err('rate_limit_exceeded')), ModelProblem.busy);
    expect(of(404, err('model_not_found')), ModelProblem.notFound);
    // OpenRouter：生成时的错误放在 200 里
    expect(of(402, err(402)), ModelProblem.balance);
    expect(of(200, err(402)), ModelProblem.balance);
    expect(of(200, err(502)), ModelProblem.busy);
    expect(of(403, err(403)), ModelProblem.other);
    expect(classifyReply(500, '<html>')!.problem, ModelProblem.busy);
    // 服务商的原话里带着 key 时打掉。
    final f = classifyReply(
      401,
      jsonEncode({
        'error': {'message': 'bad key sk-1'},
      }),
      key: 'sk-1',
    )!;
    expect(f.detail, 'bad key ***');
  });

  test('试一下：按两种接口各发一次；连不上、超时、跳转都分得清', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    final seen = <(String, String?, Map<String, dynamic>)>[];
    server.listen((req) async {
      final body = jsonDecode(await utf8.decodeStream(req)) as Map<String, dynamic>;
      seen.add((req.uri.path, req.headers.value('authorization'), body));
      switch (body['model']) {
        case 'slow':
          return;
        case 'moved':
          req.response
            ..statusCode = 307
            ..headers.set('location', 'http://127.0.0.1:${server.port}/elsewhere');
        default:
          req.response.write(jsonEncode({'choices': <Object>[], 'output': <Object>[]}));
      }
      await req.response.close();
    });
    final base = 'http://127.0.0.1:${server.port}/v1';
    ModelSetup s(String id, String model, {String key = '', String? url, String? api}) =>
        ModelSetup(provider: provider(id), baseUrl: url ?? base, model: model, api: api, key: key);
    Matcher fails(ModelProblem p) => throwsA(isA<ModelTestFailure>().having((e) => e.problem, 'problem', p));

    await testModel(s('glm', 'a', key: 'sk-1'));
    await testModel(s('openai', 'b', key: 'sk-2'));
    await testModel(s('ollama', 'c'));
    await testModel(s('custom', 'd', key: 'sk-3', api: responsesApi));
    expect(
      [for (final (path, auth, _) in seen) (path, auth)],
      [
        ('/v1/chat/completions', 'Bearer sk-1'),
        ('/v1/responses', 'Bearer sk-2'),
        ('/v1/chat/completions', null),
        ('/v1/responses', 'Bearer sk-3'),
      ],
    );
    expect(seen[0].$3['max_tokens'], 16);
    expect(seen[1].$3['max_output_tokens'], 16);
    expect(seen[3].$3['max_output_tokens'], 16);

    await expectLater(testModel(s('glm', 'moved', key: 'sk-1')), fails(ModelProblem.other));
    expect(seen.last.$1, '/v1/chat/completions', reason: '不带着 key 跟去别处');
    await expectLater(
      testModel(s('glm', 'slow'), timeout: const Duration(milliseconds: 300)),
      fails(ModelProblem.unreachable),
    );
    await expectLater(testModel(s('glm', 'a', url: 'http://127.0.0.1:1/v1')), fails(ModelProblem.unreachable));
  });
}
