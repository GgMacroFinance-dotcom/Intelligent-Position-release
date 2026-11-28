// 聊天附件（m2-spec D-51，backlog F-23 ⑥）：选文件、上传、随消息发，消息里显示附件。跑在假主机上。

import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/attachments.dart';

import 'fake_host.dart';
import 'harness.dart';

/// 1×1 的透明 PNG。
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==',
);

Harness _host() {
  final h = Harness();
  var next = 0;
  h.host.handlers.addAll({
    'upload_attachment': (req) {
      final bytes = base64Decode(req['data_base64'] as String);
      final name = req['name'] as String;
      return {
        'id': 'att-${++next}',
        'name': name,
        'mime': name.endsWith('.png') ? 'image/png' : 'text/markdown',
        'bytes': bytes.length,
      };
    },
    'send': (req) => {
      'message': {
        ...message('m9', 't9', human: '张三的手机', text: req['text'] as String, at: 9000),
        'body': {
          'kind': 'text',
          'text': req['text'],
          if (req['attachments'] != null)
            'attachments': [
              for (final id in req['attachments'] as List)
                {
                  'id': id,
                  'name': id == 'att-1' ? '图.png' : '要点.md',
                  'mime': id == 'att-1' ? 'image/png' : 'text/markdown',
                  'bytes': 9,
                },
            ],
        },
      },
      'agent_id': 'macro-1',
      'decision': null,
      'approval_id': null,
    },
    'read_attachment': (req) => {
      'attachment': {'id': req['attachment_id'], 'name': '图.png', 'mime': 'image/png', 'bytes': _png.length},
      'data_base64': base64Encode(_png),
    },
  });
  return h;
}

Future<void> _openNewChat(Harness h, WidgetTester tester) async {
  await h.savePaired();
  await h.start(tester);
  await tester.tap(find.text('对话'));
  await tester.pumpAndSettle();
  await tester.tap(find.byTooltip('新对话'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('选文件就上传，太大的不传；发消息时带上传好的，发出去后输入框里清掉', (tester) async {
    final h = _host();
    h.state.pickFiles = () async => [
      PickedFile('图.png', _png),
      PickedFile('要点.md', Uint8List.fromList(utf8.encode('# 要点'))),
      PickedFile('大.bin', Uint8List(maxAttachmentBytes + 1)),
    ];
    await _openNewChat(h, tester);
    await tester.tap(find.byKey(const ValueKey('composer-attach')));
    await tester.pumpAndSettle();

    final uploads = h.host.requests.where((r) => r['type'] == 'upload_attachment').toList();
    expect(uploads.map((r) => r['name']), ['图.png', '要点.md'], reason: '太大的不传');
    expect(base64Decode(uploads.first['data_base64'] as String), _png);
    expect(find.byKey(const ValueKey('draft-attachment-0')), findsOneWidget);
    expect(find.textContaining('太大了，最大 8 MiB'), findsOneWidget);
    expect(h.state.readyAttachments.map((a) => a.id), ['att-1', 'att-2']);

    // 去掉没传上去的那个。
    final bad = find.byKey(const ValueKey('draft-attachment-2'));
    await tester.tap(find.descendant(of: bad, matching: find.byIcon(Icons.close)));
    await tester.pumpAndSettle();
    expect(h.state.draftAttachments, hasLength(2));

    await tester.enterText(find.byType(TextField), '看看这两份');
    await tester.tap(find.byTooltip('发送'));
    await tester.pumpAndSettle();
    final sent = h.host.requests.lastWhere((r) => r['type'] == 'send');
    expect(sent['text'], '看看这两份');
    expect(sent['attachments'], ['att-1', 'att-2']);
    expect(h.state.draftAttachments, isEmpty);
    expect(find.byKey(const ValueKey('draft-attachment-0')), findsNothing);

    // 消息里：图片是缩略图（取了内容），文字附件是名字和大小。
    expect(find.byKey(const ValueKey('attachment-att-1')), findsOneWidget);
    expect(find.byKey(const ValueKey('attachment-att-2')), findsOneWidget);
    expect(h.host.requests.where((r) => r['type'] == 'read_attachment').map((r) => r['attachment_id']), ['att-1']);
    expect(
      find.descendant(of: find.byKey(const ValueKey('attachment-att-1')), matching: find.byType(Image)),
      findsOneWidget,
    );
    expect(find.textContaining('要点.md'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('只带附件、不写字也能发；主机拒了的附件写原因、不发', (tester) async {
    final h = _host();
    var calls = 0;
    h.host.handlers['upload_attachment'] = (req) {
      calls++;
      if (calls == 2) throw '附件太大，最大 8 MiB';
      return {'id': 'att-1', 'name': req['name'], 'mime': 'image/png', 'bytes': 9};
    };
    h.state.pickFiles = () async => [PickedFile('图.png', _png), PickedFile('坏.png', _png)];
    await _openNewChat(h, tester);
    await tester.tap(find.byKey(const ValueKey('composer-attach')));
    await tester.pumpAndSettle();
    expect(find.textContaining('没传上去：附件太大'), findsOneWidget);

    await tester.tap(find.byTooltip('发送'));
    await tester.pumpAndSettle();
    final sent = h.host.requests.lastWhere((r) => r['type'] == 'send');
    expect(sent['text'], '');
    expect(sent['attachments'], ['att-1'], reason: '没传上去的不带');
    expect(h.state.draftAttachments.single.error, isNotNull, reason: '没传上去的留在输入框里，可以去掉');
    await h.stop(tester);
  });

  testWidgets('没选附件也没写字：不发', (tester) async {
    final h = _host();
    h.state.pickFiles = () async => const [];
    await _openNewChat(h, tester);
    await tester.tap(find.byKey(const ValueKey('composer-attach')));
    await tester.pumpAndSettle();
    expect(h.host.requests.where((r) => r['type'] == 'upload_attachment'), isEmpty);
    await tester.tap(find.byTooltip('发送'));
    await tester.pumpAndSettle();
    expect(h.host.requests.where((r) => r['type'] == 'send'), isEmpty);
    await h.stop(tester);
  });
}
