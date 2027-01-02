// “本机”模式用哪个模型（docs/ip/desktop.md 4.1、第 7 节）：几家服务商的预设、交给内核的环境变量，
// 以及“试一下”——照内核的写法发一次最小的请求，把失败分成 key 不对、余额不足、连不上几种。

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import '../host.dart';
import '../l10n/l10n.dart';

/// 内核用的接口写法，和 `ip.yaml` 端点的 `api` 一样。
const chatApi = 'chat_completions';
const responsesApi = 'responses';

/// 能选的一家服务商。[id] 就是端点名：导入的岗位写着 `glm/…` 时能对上本机的端点（desktop.md 5.4）。
class ModelProvider {
  const ModelProvider({
    required this.id,
    required this.label,
    required this.baseUrl,
    required this.keyEnv,
    this.model = '',
    this.modelHint = '',
    this.api = chatApi,
    this.keyRequired = true,
    this.keyPage,
    this.verified = false,
  });

  final String id;
  final String label;
  final String baseUrl;

  /// key 放在哪个环境变量里交给内核。
  final String keyEnv;

  /// 预填的模型名。
  final String model;
  final String modelHint;
  final String api;
  final bool keyRequired;

  /// 去哪申请 key（或下载）。
  final String? keyPage;

  /// 用真实服务跑过岗位；没跑过的在界面上标“未验证”。
  final bool verified;

  /// 地址由人填。
  bool get custom => baseUrl.isEmpty;
}

const modelProviders = [
  ModelProvider(
    id: 'glm',
    label: '智谱 GLM',
    baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
    keyEnv: 'GLM_API_KEY',
    model: 'glm-5.4',
    keyPage: 'https://bigmodel.cn/usercenter/proj-mgmt/apikeys',
    verified: true,
  ),
  ModelProvider(
    id: 'openai',
    label: 'OpenAI',
    baseUrl: 'https://api.openai.com/v1',
    keyEnv: 'OPENAI_API_KEY',
    model: 'gpt-6-luna',
    // 推理模型带工具时只能走 Responses 接口（rust/ip.example.yaml）。
    api: responsesApi,
    keyPage: 'https://platform.openai.com/api-keys',
    verified: true,
  ),
  ModelProvider(
    id: 'openrouter',
    label: 'OpenRouter',
    baseUrl: 'https://openrouter.ai/api/v1',
    keyEnv: 'OPENROUTER_API_KEY',
    modelHint: '<厂商>/<模型>',
    keyPage: 'https://openrouter.ai/keys',
  ),
  ModelProvider(
    id: 'ollama',
    label: '本机 Ollama',
    baseUrl: 'http://127.0.0.1:11434/v1',
    keyEnv: 'OLLAMA_API_KEY',
    modelHint: '已经下载好的模型名，要支持工具调用',
    keyRequired: false,
    keyPage: 'https://ollama.com/download',
  ),
  ModelProvider(id: 'custom', label: '其他（兼容 OpenAI）', baseUrl: '', keyEnv: 'OPENIP_CUSTOM_API_KEY', keyRequired: false),
];

/// 选好的模型。内核启动时经环境变量拿到（[toEnv]），不写进配置文件。
class ModelSetup {
  const ModelSetup({
    required this.provider,
    String? endpoint,
    required this.baseUrl,
    required this.model,
    String? api,
    this.key = '',
  }) : _endpoint = endpoint,
       _api = api;

  /// 从人填的内容整理出来；填得不对抛 [FormatException]，`message` 是给人看的话。
  factory ModelSetup.parse(
    ModelProvider provider, {
    String? endpoint,
    String url = '',
    required String model,
    String? api,
    String key = '',
  }) {
    final ep = (endpoint ?? provider.id).trim();
    if (!_endpointPattern.hasMatch(ep)) {
      throw FormatException(tr('端点名只能用小写英文字母、数字、- 和 _，且以字母或数字开头，最多 32 个字'));
    }
    final k = key.trim();
    final m = model.trim();
    if (k.isEmpty && provider.keyRequired) throw FormatException(tr('请填 key'));
    if (!RegExp(r'^[\x21-\x7e]*$').hasMatch(k)) throw FormatException(tr('key 里有空格或中文，看看是不是多复制了'));
    if (m.isEmpty) throw FormatException(tr('请填模型名'));
    final chosenApi = api ?? provider.api;
    if (chosenApi != chatApi && chosenApi != responsesApi) throw FormatException(tr('接口协议不支持'));
    return ModelSetup(
      provider: provider,
      endpoint: ep,
      baseUrl: provider.custom ? _parseUrl(url) : provider.baseUrl,
      model: m,
      api: chosenApi,
      key: k,
    );
  }

  static final _endpointPattern = RegExp(r'^[a-z0-9][a-z0-9_-]{0,31}$');

  /// 给同一服务商再加一个端点时，挑一个还没被占用的端点名（如 `openai` → `openai-2` → `openai-3`）。
  static String suggestEndpoint(ModelProvider provider, Iterable<String> existing) {
    final used = existing.toSet();
    if (!used.contains(provider.id)) return provider.id;
    for (var n = 2; ; n++) {
      final candidate = '${provider.id}-$n';
      if (!used.contains(candidate)) return candidate;
    }
  }

  /// 端点对应的 API key 环境变量名：沿用默认端点名时保持旧变量名，自定义端点名按无冲突编码生成独立变量名。
  static String keyEnvFor(ModelProvider provider, String endpoint) {
    if (endpoint == provider.id) return provider.keyEnv;
    final encoded = StringBuffer('OPENIP_MODEL_KEY_');
    for (final unit in endpoint.codeUnits) {
      if (unit >= 0x61 && unit <= 0x7a) {
        encoded.writeCharCode(unit - 0x20);
      } else if (unit >= 0x30 && unit <= 0x39) {
        encoded.writeCharCode(unit);
      } else if (unit >= 0x41 && unit <= 0x5a) {
        encoded
          ..write('_2_')
          ..writeCharCode(unit);
      } else if (unit == 0x5f) {
        encoded.write('_0_');
      } else if (unit == 0x2d) {
        encoded.write('_1_');
      } else {
        encoded
          ..write('_x')
          ..write(unit.toRadixString(16))
          ..write('_');
      }
    }
    return encoded.toString();
  }

  final ModelProvider provider;
  final String? _endpoint;
  final String baseUrl;
  final String model;
  final String? _api;
  final String key;

  /// 端点名；没单独起名时用服务商的 id（`glm`、`openai` 等）。
  String get endpoint => _endpoint ?? provider.id;

  /// 接口写法；没单独选时用服务商的默认写法。
  String get api => _api ?? provider.api;

  /// 这个端点的 key 放进哪个环境变量交给内核。
  String get keyEnv => keyEnvFor(provider, endpoint);

  /// 岗位的 `model` 写法：`<端点>/<模型>`。
  String get slot => '$endpoint/$model';

  /// 明文连别的机器：key 和消息会明文经过网络，要人勾“我信任这个网络”。
  bool get needsTrust => urlNeedsTrust(baseUrl);

  static const _env = 'OPENIP_MODEL';

  /// 预算预检只比较端点、模型和价格，凭据只交给本机子进程。
  Map<String, String> get descriptor => {'endpoint': endpoint, 'base_url': baseUrl, 'model': model};

  /// 交给本机内核：默认端点在列表第一项，凭据分开保存。
  static Map<String, String> catalogueEnv(List<ModelSetup> models) {
    if (models.length == 1) return models.single.toEnv();
    final envs = models.map((m) => m.toEnv()).toList();
    return {
      for (final env in envs)
        for (final e in env.entries)
          if (e.key != _env) e.key: e.value,
      _env: jsonEncode([for (final env in envs) jsonDecode(env[_env]!)]),
    };
  }

  static List<ModelSetup> catalogueFromEnv(Map<String, String> env) {
    try {
      final value = jsonDecode(env[_env] ?? 'null');
      final entries = value is List ? value : [value];
      return [
        for (final entry in entries) ?fromEnv({...env, _env: jsonEncode(entry)}),
      ];
    } catch (_) {
      return [];
    }
  }

  /// 一个端点的格式兼容既有的本机内核。
  Map<String, String> toEnv() => {
    _env: jsonEncode({
      'endpoint': endpoint,
      'base_url': baseUrl,
      'api': api,
      'model': model,
      if (key.isNotEmpty) 'api_key_env': keyEnv,
    }),
    if (key.isNotEmpty) keyEnv: key,
  };

  /// 从存着的环境变量读回来；没设过或认不出时为 null，当作还没选。
  static ModelSetup? fromEnv(Map<String, String> env) {
    try {
      final j = jsonDecode(env[_env] ?? '') as Map<String, dynamic>;
      final endpoint = (j['endpoint'] as String).trim();
      final baseUrl = (j['base_url'] as String).trim();
      final model = (j['model'] as String).trim();
      final api = j['api'] as String?;
      if (endpoint.isEmpty || endpoint.contains('/') || baseUrl.isEmpty || model.isEmpty) return null;
      if (api != null && api != chatApi && api != responsesApi) return null;
      final provider = _providerFor(baseUrl, api);
      final envKey = j['api_key_env'] as String?;
      return ModelSetup(
        provider: provider,
        endpoint: endpoint,
        baseUrl: baseUrl,
        model: model,
        api: api ?? provider.api,
        key: envKey != null && envKey.isNotEmpty ? env[envKey] ?? '' : '',
      );
    } catch (_) {
      return null;
    }
  }

  static ModelProvider _providerFor(String baseUrl, String? api) {
    final normalized = baseUrl.replaceFirst(RegExp(r'/+$'), '');
    for (final p in modelProviders) {
      if (!p.custom && p.baseUrl == normalized && (api == null || p.api == api)) return p;
    }
    return modelProviders.firstWhere((p) => p.custom);
  }

  static String _parseUrl(String input) {
    var text = input.trim();
    if (text.isEmpty) throw FormatException(tr('请填接口地址，例如 https://api.example.com/v1'));
    if (!text.contains('://')) text = 'https://$text';
    final uri = Uri.tryParse(text);
    if (uri == null ||
        !const {'http', 'https'}.contains(uri.scheme) ||
        uri.host.isEmpty ||
        uri.userInfo.isNotEmpty ||
        uri.hasQuery ||
        uri.hasFragment) {
      throw FormatException(tr('接口地址要像 https://api.example.com/v1 这样'));
    }
    // 常见的是把整条请求地址贴进来：内核自己会接上后半段。
    return text.replaceFirst(RegExp(r'(/chat/completions|/responses)?/*$'), '');
  }
}

/// 明文、又不是本机的地址；还没填完、认不出的不算。
bool urlNeedsTrust(String url) {
  final uri = Uri.tryParse(url.trim());
  if (uri == null || uri.scheme != 'http' || uri.host.isEmpty) return false;
  return HostAddress.parse(uri.origin).needsTrust;
}

/// “试一下”没成的原因。
enum ModelProblem {
  key('key 不对，或者已经停用'),
  balance('余额或额度不足'),
  unreachable('连不上'),
  notFound('模型名或接口地址不对'),
  busy('服务商说请求太多或太忙，过一会儿再试'),
  other('服务商没有接受这次请求');

  const ModelProblem(this._label);
  final String _label;
  String get label => tr(_label);
}

class ModelTestFailure implements Exception {
  const ModelTestFailure(this.problem, [this.detail = '']);

  final ModelProblem problem;

  /// 服务商或系统的原话，已经去掉 key。
  final String detail;

  @override
  String toString() => detail.isEmpty ? problem.label : '${problem.label}\n$detail';
}

typedef ModelTester = Future<void> Function(ModelSetup setup);

/// 发一次最小的请求（最多 16 个 token）。成了正常返回，没成抛 [ModelTestFailure]。
Future<void> testModel(ModelSetup s, {Duration timeout = const Duration(seconds: 60)}) async {
  final responses = s.api == responsesApi;
  final client = HttpClient()
    ..connectionTimeout = const Duration(seconds: 10)
    // 和内核一样认系统环境里的代理。
    ..findProxy = HttpClient.findProxyFromEnvironment;
  final int status;
  final String body;
  try {
    (status, body) = await () async {
      final req = await client.postUrl(Uri.parse('${s.baseUrl}/${responses ? 'responses' : 'chat/completions'}'));
      // 不跟着跳转走，免得把 key 带去别的地方。
      req.followRedirects = false;
      req.headers.contentType = ContentType.json;
      if (s.key.isNotEmpty) req.headers.set(HttpHeaders.authorizationHeader, 'Bearer ${s.key}');
      req.add(
        utf8.encode(
          jsonEncode(
            responses
                ? {'model': s.model, 'input': 'hi', 'max_output_tokens': 16}
                : {
                    'model': s.model,
                    'messages': [
                      {'role': 'user', 'content': 'hi'},
                    ],
                    'max_tokens': 16,
                  },
          ),
        ),
      );
      final res = await req.close();
      return (res.statusCode, await res.transform(const Utf8Decoder(allowMalformed: true)).join());
    }().timeout(timeout);
  } on TimeoutException {
    throw ModelTestFailure(ModelProblem.unreachable, tr('等了 {n} 秒没有回复', {'n': timeout.inSeconds}));
  } on Exception catch (e) {
    throw ModelTestFailure(ModelProblem.unreachable, _clean('$e', s.key));
  } finally {
    client.close(force: true);
  }
  final failure = classifyReply(status, body, key: s.key);
  if (failure != null) throw failure;
}

/// 看懂服务商的回复：成了返回 null。
///
/// 错误代码按各家文档（2026-12 查的）：智谱 401 是 1000–1005，1113 欠费，1308–1321 套餐额度用完，1211 模型不存在；
/// OpenAI 的 `insufficient_quota`、`credit_balance_exhausted`、`*_limit_exceeded` 是余额或花费上限；
/// OpenRouter 402 是余额不足，生成时的错误可能放在 200 里。
ModelTestFailure? classifyReply(int status, String body, {String key = ''}) {
  Object? json;
  try {
    json = jsonDecode(body);
  } catch (_) {}
  final error = json is Map ? json['error'] : null;
  final code = error is Map ? '${error['code'] ?? ''}' : '';
  final type = error is Map ? '${error['type'] ?? ''}' : '';
  final said = error is Map ? '${error['message'] ?? ''}' : (error is String ? error : '');
  if (status >= 200 && status < 300 && error == null) {
    if (json is Map && (json['choices'] is List || json['output'] is List)) return null;
    return ModelTestFailure(ModelProblem.notFound, tr('这个地址回的不是兼容 OpenAI 的内容'));
  }
  // 200 里带的错误，代码就是 HTTP 状态。
  final http = status >= 400 ? status : int.tryParse(code) ?? status;
  final glm = int.tryParse(code) ?? 0;
  final problem = switch (http) {
    _ when http == 402 || type == 'insufficient_quota' || code == 'insufficient_quota' => ModelProblem.balance,
    _ when code == 'credit_balance_exhausted' || RegExp(r'_(spend|usage)_limit_exceeded$').hasMatch(code) =>
      ModelProblem.balance,
    429 when glm == 1113 || (glm >= 1308 && glm <= 1321 && glm != 1313) => ModelProblem.balance,
    401 => ModelProblem.key,
    404 => ModelProblem.notFound,
    400 when glm == 1211 || code == 'model_not_found' => ModelProblem.notFound,
    408 || 429 || >= 500 => ModelProblem.busy,
    _ => ModelProblem.other,
  };
  return ModelTestFailure(problem, _clean(said.isEmpty ? 'HTTP $status' : said, key));
}

String _clean(String text, String key) {
  final t = (key.isEmpty ? text : text.replaceAll(key, '***')).trim();
  return t.length > 300 ? '${t.substring(0, 300)}…' : t;
}
