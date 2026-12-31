// 导入、导出接口的客户端，连本机起的真 HTTP 服务（回的内容是写死的，不是真内核）。

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/host.dart';
import 'package:ip_app/src/pack_client.dart';

void main() {
  late HttpServer server;
  late PackClient client;
  final seen = <(String, String, String?, List<int>)>[];
  late (int, Object) reply;

  setUp(() async {
    seen.clear();
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((req) async {
      final body = [for (final part in await req.toList()) ...part];
      seen.add((req.method, req.uri.path, req.headers.value('authorization'), body));
      final (status, out) = reply;
      req.response.statusCode = status;
      out is List<int> ? req.response.add(out) : req.response.write(jsonEncode(out));
      await req.response.close();
    });
    client = PackClient(HostAddress.parse('http://127.0.0.1:${server.port}'), 't0k');
  });
  tearDown(() => server.close(force: true));

  test('预览传整个文件，导入带上选的', () async {
    final file = XFile.fromData(Uint8List.fromList(List.generate(300, (i) => i % 256)), path: '/tmp/a.ipctx');
    reply = (
      200,
      {
        'id': 'p1',
        'report': {'name': '宏观组', 'exported_ms': 5, 'previous_ms': null, 'context': null},
      },
    );
    final (id, report) = await client.preview(file);
    expect((id, report.name, report.previousMs, report.context), ('p1', '宏观组', null, null));
    expect((seen.last.$1, seen.last.$2, seen.last.$3), ('POST', '/pack/preview', 'Bearer t0k'));
    expect(seen.last.$4, await file.readAsBytes());

    reply = (
      200,
      {
        'report': {
          'missing_prices': [
            {'role': 'a', 'model': 'm/x'},
            {'role': 'b', 'model': 'm/x'},
          ],
        },
        'backup': 'backups/import-1',
      },
    );
    final (done, backup) = await client.import('p1', take: {'role/a'}, prices: {'m/x': const PackPrice(1, 2)});
    expect(backup, 'backups/import-1');
    expect(done.unpriced, {
      'm/x': ['a', 'b'],
    });
    expect(jsonDecode(utf8.decode(seen.last.$4)), {
      'id': 'p1',
      'choices': {
        'take': ['role/a'],
        'prices': {
          'm/x': {'input': 1.0, 'output': 2.0},
        },
      },
    });
  });

  test('出错时用内核说的话；没有这套接口的旧主机说明白', () async {
    reply = (409, {'error': '这次预览已经过期了，重新选一次文件'});
    await expectLater(client.import('x'), throwsA(isA<PackError>().having((e) => e.message, '', contains('过期'))));
    reply = (
      422,
      {
        'error': '查到像密钥的内容，没有导出',
        'findings': [
          {'place': '岗位 macro', 'count': 2},
        ],
      },
    );
    await expectLater(
      client.export('x'),
      throwsA(isA<PackSecrets>().having((e) => e.findings.single.place, '', '岗位 macro')),
    );
    reply = (404, <int>[]);
    await expectLater(client.contents(), throwsA(isA<PackError>().having((e) => e.message, '', contains('不支持'))));
    reply = (200, utf8.encode('<html>'));
    await expectLater(client.contents(), throwsA(isA<PackError>().having((e) => e.message, '', contains('看不懂'))));
    await server.close(force: true);
    await expectLater(client.contents(), throwsA(isA<PackError>().having((e) => e.message, '', contains('连不上'))));
  });

  test('完整导出只回传预览的快照标识，不传路径', () async {
    reply = (200, {'context': 2, 'context_snapshot': 'abc'});
    final preview = await client.contents();
    expect(preview.context, 2);
    expect(preview.contextSnapshot, 'abc');
    reply = (200, [80, 75]);
    await client.export('group', contextSnapshot: preview.contextSnapshot);
    expect(jsonDecode(utf8.decode(seen.last.$4)), {'name': 'group', 'redact': false, 'context_snapshot': 'abc'});
  });

  test('导出回原样的字节', () async {
    reply = (200, [0x50, 0x4b, 3, 4, 255]);
    expect(await client.export('宏观组', redact: true), [0x50, 0x4b, 3, 4, 255]);
    expect(jsonDecode(utf8.decode(seen.last.$4)), {'name': '宏观组', 'redact': true});
  });
}
