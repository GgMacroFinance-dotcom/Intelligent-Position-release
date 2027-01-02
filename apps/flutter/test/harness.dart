// 界面测试用的整套 App：假主机、内存里的安全存储、假的配对。

import 'dart:async';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/main.dart';
import 'package:ip_app/src/app_state.dart';
import 'package:ip_app/src/desktop/kernel.dart';
import 'package:ip_app/src/desktop/model_setup.dart';
import 'package:ip_app/src/host.dart';
import 'package:ip_app/src/host_http.dart';
import 'package:ip_app/src/local_tools.dart';
import 'package:ip_app/src/notifications.dart';
import 'package:ip_app/src/pack_client.dart';
import 'package:ip_app/src/pairing.dart';
import 'package:ip_app/src/protocol/client.dart';
import 'package:ip_app/src/protocol/models.dart' hide Json;
import 'package:ip_app/src/protocol/wire.dart' show HostStatus;
import 'package:ip_app/src/push/lock_push.dart';
import 'package:ip_app/src/qr/scanner.dart';
import 'package:ip_app/src/storage.dart';
import 'package:ip_app/src/desktop/pricing.dart';
import 'package:ip_app/src/tool_client.dart' show ListedTool, ToolClient, ToolsView;
import 'package:ip_app/src/ui/shell/cosmos.dart';
import 'package:ip_app/src/workspace_backup.dart';

import 'fake_host.dart';

class Harness {
  Harness({
    QrScanner? scanner,
    LockPush? lockPush,
    KernelSupervisor? kernel,
    SecretStore? keyStore,
    SecretStore? hostStore,
    SecretStore? toolStore,
  }) {
    localTools = LocalTools(toolStore ?? secrets);
    installDefaults(host);
    state = AppState(
      store: HostStore(hostStore ?? secrets),
      notifier: notifier,
      scanner: scanner,
      lockPush: lockPush,
      kernel: kernel,
      modelKeys: ModelKeyStore(keyStore ?? secrets),
      modelTester: (setup) async {
        tested.add(setup);
        if (testFailure case final f?) throw f;
      },
      pickPack: () async => pickedPack,
      savePack: (name, bytes) async {
        savedPacks[name] = bytes;
        return '/tmp/$name';
      },
      packClientFactory: (h, token) => packs..connected.add((h.text, token)),
      pickBackup: () async => pickedBackup,
      saveBackup: (name, bytes) async {
        savedBackups[name] = bytes;
        return '/tmp/$name';
      },
      backupClientFactory: (h, token) => backups..connected.add((h.text, token)),
      localTools: localTools,
      toolClientFactory: (_, _) => tools,
      prefs: hostStore ?? secrets,
      clientFactory: (h, token) => IpClient(wsUri: h.wsUri, token: token, connector: host.connect),
      pairer: (h, code) async {
        paired.add((h, code));
        if (code != '123456') throw const PairingError('配对码不对、过期了或者已经用过');
        return Claimed.fromJson({
          'token': 'ipd_abc',
          'device': {
            'id': 'd1',
            'name': '张三的手机',
            'scope': 'daily',
            'paired_at_ms': 1,
            'last_seen_ms': 1,
            'online': true,
          },
        });
      },
    );
  }

  final host = FakeHost();
  final notifier = FakeNotifier();
  final secrets = MemorySecretStore();
  final paired = <(HostAddress, String)>[];
  late final AppState state;

  /// “工具”页存的，和内核的“工具”接口。
  late final LocalTools localTools;
  final tools = FakeTools();

  /// “试一下”试过哪些，要它失败时给 [testFailure]；选文件框选中的 I.P. 包。
  final tested = <ModelSetup>[];
  ModelTestFailure? testFailure;
  XFile? pickedPack;

  /// 内核的导入、导出接口；导出的包存成了什么。
  final packs = FakePacks();
  final savedPacks = <String, Uint8List>{};

  /// 工作区备份与恢复接口。
  final backups = FakeBackups();
  XFile? pickedBackup;
  final savedBackups = <String, Uint8List>{};

  /// 已经选过模型：本机模式不走引导。
  Future<void> saveModel() =>
      ModelKeyStore(secrets).save(ModelSetup.parse(modelProviders.first, model: 'glm-5.4', key: 'sk-old').toEnv());

  Future<void> start(WidgetTester tester, {Size size = const Size(390, 844), double devicePixelRatio = 1}) async {
    // 宽窗口的天穹一直在流动，pumpAndSettle 会等不完；测试里停在一帧。
    CosmosBackdrop.animate = false;
    tester.view.physicalSize = size * devicePixelRatio;
    tester.view.devicePixelRatio = devicePixelRatio;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(IpApp(state: state));
    await state.init();
    await tester.pumpAndSettle();
  }

  /// 已经配对过：存储里有主机和令牌。
  Future<void> savePaired() =>
      HostStore(secrets)
          .save(HostEntry(address: HostAddress.parse('https://ip.example.com'), deviceName: '张三的手机'), 'ipd_abc');

  /// 打开设置（底栏左下角的“我”）。手机上设置先是一张目录，传 [page]（“通用”“通知”“设备”……）点进那一页；
  /// 宽窗口里目录在左边，同样点一下。
  Future<void> openSettings(WidgetTester tester, {String? page}) async {
    await tester.tap(find.byTooltip('我').first);
    await tester.pumpAndSettle();
    if (page == null) return;
    final compact = find.byKey(const ValueKey('settings-compact'));
    final item = compact.evaluate().isNotEmpty
        ? find.descendant(of: compact, matching: find.text(page)).first
        : find.text(page).hitTestable().first;
    await tester.tap(item);
    await tester.pumpAndSettle();
  }

  /// 打开天穹右下角的“面板”，切到 [section]（“待办”“对话”“任务”“岗位”）。手机上左栏是抽屉，先打开。
  Future<void> openPanel(WidgetTester tester, String section) async {
    await tester.tap(find.byKey(const ValueKey('panel-bubble')));
    await tester.pumpAndSettle();
    final menu = find.byKey(const ValueKey('sheet-menu'));
    if (menu.evaluate().isNotEmpty) {
      await tester.tap(menu.first);
      await tester.pumpAndSettle();
    }
    final key = switch (section) {
      '待办' => 'inbox',
      '对话' => 'chat',
      '任务' => 'tasks',
      '岗位' => 'roles',
      _ => throw ArgumentError(section),
    };
    await tester.tap(find.byKey(ValueKey('panel-section-$key')));
    await tester.pumpAndSettle();
  }

  /// 在设置里往下滚到 `finder`（手机上设置整屏，内容可能在屏幕外）。宽窗口不用滚。
  Future<void> scrollMe(WidgetTester tester, Finder finder) async {
    final compact = find.byKey(const ValueKey('settings-compact'));
    if (compact.evaluate().isEmpty) return;
    await tester.scrollUntilVisible(
      finder,
      200,
      scrollable: find.descendant(of: compact, matching: find.byType(Scrollable)).first,
    );
    // 列表提前建好了屏幕外的一截，找得到不等于看得见：再滚到它整个露出来。
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
  }

  Future<void> stop(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    state.dispose();
    await tester.pump(const Duration(seconds: 1));
  }
}

/// 假的导入、导出接口：预览回 [report]，导入记下选了什么。
class FakePacks implements PackClient {
  /// 每次用时连的是哪、带的哪个令牌。
  final connected = <(String, String)>[];
  Json report = {};
  Json contentsJson = {};

  /// 给了时，对应的那一步抛它。
  PackError? previewError;
  PackError? importError;

  final imports = <(String, Set<String>, Map<String, PackPrice>)>[];
  final exports = <(String, bool)>[];
  String? exportedSnapshot;

  @override
  HostAddress get host => throw UnimplementedError();
  @override
  String get token => throw UnimplementedError();

  @override
  Future<(String, PackReport)> preview(XFile file) async {
    if (previewError case final e?) throw e;
    return ('p1', PackReport.fromJson(report));
  }

  @override
  Future<(PackReport, String)> import(
    String id, {
    Set<String> take = const {},
    Map<String, PackPrice> prices = const {},
  }) async {
    if (importError case final e?) throw e;
    imports.add((id, take, prices));
    return (PackReport.fromJson(report), '/data/backups/import-1');
  }

  @override
  Future<PackContents> contents() async => PackContents.fromJson(contentsJson);

  @override
  Future<Uint8List> export(String name, {bool redact = false, String? contextSnapshot}) async {
    exportedSnapshot = contextSnapshot;
    exports.add((name, redact));
    return Uint8List.fromList([0x50, 0x4b, 3, 4]);
  }
}

class FakeBackups implements BackupClient {
  final connected = <(String, String)>[];
  Json summaryJson = {
    'desktop_version': '0.0.1',
    'ip_db_bytes': 4096,
    'tcms_db_bytes': 2048,
    'has_ip_yaml': true,
    'context_files': 5,
    'data_files': 3,
    'total_bytes': 123456,
    'busy_agents': <String>[],
  };
  Json previewJson = {
    'id': 'b1',
    'exported_ms': 1700000000000,
    'desktop_version': '0.0.1',
    'ip_schema': 1,
    'tcms_schema': 1,
    'has_ip_yaml': true,
    'context_files': 5,
    'data_files': 3,
    'file_count': 11,
    'total_bytes': 123456,
    'notes': ['备份不含系统安全存储里的模型 API key。'],
  };
  BackupError? previewError;
  BackupError? restoreError;
  final restoredIds = <String>[];
  int exports = 0;

  @override
  HostAddress get host => throw UnimplementedError();
  @override
  String get token => throw UnimplementedError();

  @override
  Future<WorkspaceSummary> summary() async => WorkspaceSummary.fromJson(summaryJson);

  @override
  Future<Uint8List> exportBackup() async {
    exports++;
    return Uint8List.fromList([0x50, 0x4b, 3, 4, 1, 2]);
  }

  @override
  Future<RestorePreview> previewRestore(XFile file) async {
    if (previewError case final e?) throw e;
    return RestorePreview.fromJson(previewJson);
  }

  @override
  Future<String> restore(String id) async {
    if (restoreError case final e?) throw e;
    restoredIds.add(id);
    return '/data/backups/restore-1';
  }
}

/// 假的“工具”接口：情况回 [viewJson]，试连记下来、回 [offers]。
class FakeTools implements ToolClient {
  Pricing current = const Pricing(prices: {'glm/glm-5.4': null});
  Pricing? proposed;
  Map<String, String>? candidateSeen;
  List<Map<String, String>> retainedSeen = const [];
  PriceChanges? saved;
  @override
  Future<Pricing> hostPrices() async => current;

  @override
  Future<Pricing> pricing({
    Map<String, String>? candidate,
    List<Map<String, String>> additional = const [],
    PriceChanges edits = const {},
    bool save = false,
  }) async {
    if (candidate != null) {
      candidateSeen = candidate;
      retainedSeen = additional;
    }
    if (save) {
      saved = edits;
      return current = Pricing(prices: edits);
    }
    if (edits.isNotEmpty) {
      return Pricing(
        missing: {
          for (final e in current.missing.entries)
            if (edits[e.key] == null) e.key: e.value,
        },
      );
    }
    return candidate == null ? current : proposed ?? current;
  }

  HostStatus? sample;
  int samples = 0;

  @override
  Future<HostStatus> hostStatus() async {
    samples++;
    return sample ?? (throw const HostHttpError('offline'));
  }

  Json viewJson = {'servers': <Object>[], 'needs': <Object>[]};
  int views = 0;

  final tested = <LocalTool>[];
  List<String> offers = const [];
  HostHttpError? testError;

  /// 给了时，试连等它完成；[testCancelled] 记下是不是被停了。
  Completer<void>? gate;
  bool testCancelled = false;

  @override
  HostAddress get host => throw UnimplementedError();
  @override
  String get token => throw UnimplementedError();

  @override
  Future<ToolsView> view() async {
    views++;
    return ToolsView.fromJson(viewJson);
  }

  @override
  Future<List<ListedTool>> test(LocalTool tool, {Future<void>? cancel}) async {
    tested.add(tool);
    if (gate case final g?) {
      await Future.any([
        g.future,
        ?cancel?.then((_) {
          testCancelled = true;
          throw const HostHttpError('断开了');
        }),
      ]);
    }
    if (testError case final e?) throw e;
    return [
      for (final name in offers) ListedTool.fromJson({'name': name, 'description': '说明 $name'}),
    ];
  }
}

/// 记下弹了什么、撤了什么，能模拟人点通知。
class FakeNotifier implements SystemNotifier {
  final shown = <Alert>[];
  final cancelled = <String>[];
  bool allow = true;
  int asked = 0;
  AlertTap? _onTap;

  void tap(String? threadId) => _onTap!(threadId);

  @override
  Future<void> init(AlertTap onTap) async => _onTap = onTap;

  @override
  Future<bool> requestPermission() async {
    asked++;
    return allow;
  }

  @override
  Future<void> show(Alert alert) async => shown.add(alert);

  @override
  Future<void> cancel(String tag) async => cancelled.add(tag);
}
