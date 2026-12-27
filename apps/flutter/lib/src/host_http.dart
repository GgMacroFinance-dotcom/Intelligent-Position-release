// `/ws` 以外、主机给“管理”权限用的 HTTP 接口怎么发：带令牌，连不上时说人话。导入导出（pack_client.dart）和
// “工具”页（tool_client.dart）共用。

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'host.dart';
import 'l10n/l10n.dart';

/// `message` 是给人看的话。
class HostHttpError implements Exception {
  const HostHttpError(this.message);
  final String message;

  @override
  String toString() => message;
}

class HostHttp {
  const HostHttp(this.host, this.token);

  final HostAddress host;
  final String token;

  /// 回状态码和正文；没连上、断了、超过 [limit] 时抛 [HostHttpError]。[cancel] 完成时断开，主机那边跟着停。
  Future<(int, Uint8List)> send(
    String method,
    String path, {
    ContentType? type,
    int? length,
    Stream<List<int>>? body,
    required Duration limit,
    Future<void>? cancel,
  }) async {
    final http = HttpClient()..connectionTimeout = const Duration(seconds: 15);
    unawaited(cancel?.then((_) => http.close(force: true)));
    try {
      final req = await http.openUrl(method, host.origin.replace(path: path));
      req.headers.set(HttpHeaders.authorizationHeader, 'Bearer $token');
      if (body != null) {
        req.headers.contentType = type ?? ContentType.json;
        if (length != null) req.contentLength = length;
        await req.addStream(body).timeout(limit);
      }
      final res = await req.close().timeout(limit);
      final out = BytesBuilder(copy: false);
      await res.forEach(out.add).timeout(limit);
      return (res.statusCode, out.takeBytes());
    } on TimeoutException {
      throw HostHttpError(tr('等内核的回复超时了'));
    } on SocketException catch (e) {
      throw HostHttpError(tr('连不上主机：{message}', {'message': e.osError?.message ?? e.message}));
    } on HttpException catch (e) {
      throw HostHttpError(tr('连不上主机：{message}', {'message': e.message}));
    } on HandshakeException {
      throw HostHttpError(tr('HTTPS 证书校验没通过。App 不会跳过证书校验，请检查主机的证书'));
    } finally {
      http.close(force: true);
    }
  }
}
