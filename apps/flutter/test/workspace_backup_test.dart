// 本机工作区的完整备份、恢复与换机迁移（docs/ip/desktop.md 4.3）。

import 'dart:typed_data';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/workspace_backup.dart';

import 'harness.dart';
import 'local_mode_test.dart' show FakeKernel;

final _validZip = XFile.fromData(Uint8List.fromList([0x50, 0x4b, 3, 4, 0, 1]), path: '/tmp/work.ipbak');

Finder _k(String key) => find.byKey(ValueKey(key));

Future<void> _tap(WidgetTester tester, Finder f) async {
  await tester.ensureVisible(f);
  await tester.tap(f);
  await tester.pumpAndSettle();
}

void main() {
  test('备份文件粗查与文件名格式', () async {
    expect(suggestedBackupFileName(now: DateTime(2027, 1, 2, 9, 5)), 'OpenIP-Partner-backup-20270102-0905.ipbak');
    expect(await inspectBackupFile(_validZip), 6);
    final wrongExt = XFile.fromData(Uint8List.fromList([0x50, 0x4b, 3, 4]), path: '/tmp/work.zip');
    await expectLater(inspectBackupFile(wrongExt), throwsFormatException);
    final badMagic = XFile.fromData(Uint8List.fromList([1, 2, 3, 4]), path: '/tmp/work.ipbak');
    await expectLater(inspectBackupFile(badMagic), throwsFormatException);
  });

  testWidgets('本机设置备份工作区：显示统计、有员工干活时禁止导出、空闲时导出并保存', (tester) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    h.backups.summaryJson = {...h.backups.summaryJson, 'busy_agents': ['doc-1']};
    await h.start(tester, size: const Size(1280, 800));
    await h.openSettings(tester);

    await _tap(tester, _k('workspace-backup'));
    expect(find.textContaining('doc-1'), findsOneWidget);
    expect(tester.widget<FilledButton>(_k('workspace-backup-save')).onPressed, isNull);
    await _tap(tester, find.widgetWithText(TextButton, '关闭'));

    h.backups.summaryJson = {...h.backups.summaryJson, 'busy_agents': <String>[]};
    await _tap(tester, _k('workspace-backup'));
    await _tap(tester, _k('workspace-backup-save'));
    expect(h.backups.exports, 1);
    expect(h.savedBackups.keys.single, endsWith('.ipbak'));
    expect(_k('workspace-backup-saved'), findsOneWidget);
    await h.stop(tester);
  });

  testWidgets('本机设置恢复工作区：拦截坏文件、预览后暂存恢复并重启内核', (tester) async {
    final kernel = FakeKernel()..instant = true;
    final h = Harness(kernel: kernel);
    await h.saveModel();
    h.secrets.values['local.mode'] = 'on';
    h.host.handlers['who_am_i'] = (_) => {'device': null, 'scope': 'admin'};
    await h.start(tester, size: const Size(1280, 800));
    expect(kernel.starts, 1);
    await h.openSettings(tester);

    await _tap(tester, _k('workspace-restore'));
    h.pickedBackup = XFile.fromData(Uint8List.fromList([1, 2, 3, 4]), path: '/tmp/bad.ipbak');
    await _tap(tester, _k('workspace-restore-pick'));
    expect(_k('workspace-restore-error'), findsOneWidget);
    expect(_k('workspace-restore-preview'), findsNothing);

    h.pickedBackup = _validZip;
    await _tap(tester, _k('workspace-restore-pick'));
    expect(_k('workspace-restore-preview'), findsOneWidget);
    expect(find.textContaining('共 11 个文件'), findsOneWidget);

    await _tap(tester, _k('workspace-restore-confirm'));
    expect(h.backups.restoredIds, ['b1']);
    expect(kernel.starts, 2);
    expect(_k('workspace-restore-done'), findsOneWidget);
    expect(find.textContaining('/data/backups/restore-1'), findsOneWidget);
    await h.stop(tester);
  });
}
