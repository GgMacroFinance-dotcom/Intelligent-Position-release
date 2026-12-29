// 两个产品的身份互不相同（docs/ip/desktop.md 4.5）。CI 里跑两遍：
//   flutter test test/product_test.dart             ToB 的 App
//   tool/personal.sh test test/product_test.dart    桌面版（ToC）

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/desktop/autostart.dart';
import 'package:ip_app/src/l10n/l10n.dart';
import 'package:ip_app/src/product.dart';

String find(String path, String pattern) =>
    RegExp(pattern, multiLine: true).firstMatch(File(path).readAsStringSync())!.group(1)!;

/// product/personal.env 里写的。
Map<String, String> personal() => {
  for (final m in RegExp(
    r'^(IP_[A-Z_]+)="([^"]+)"$',
    multiLine: true,
  ).allMatches(File('product/personal.env').readAsStringSync()))
    m[1]!: m[2]!,
};

/// 这次编的产品里，系统认得出的每一样。
final identity = {
  'IP_NAME': kProductName,
  'IP_NAME_EN': kProductNameEn,
  'IP_FILE_NAME': kProductFileName,
  'linux': kLinuxAppId,
  'windows': kWindowsAppId,
  'IP_WINDOWS_TOAST_GUID': kWindowsToastGuid,
  'IP_RELEASE_TAG': kReleaseTag,
};

void main() {
  test('ToB 的 App：发布过的身份一个都没变', () {
    expect(identity, {
      'IP_NAME': 'intelligent-position',
      'IP_NAME_EN': 'intelligent-position',
      'IP_FILE_NAME': 'intelligent-position',
      'linux': 'dev.intelligent_position.ip_app',
      'windows': 'IntelligentPosition.IpApp',
      'IP_WINDOWS_TOAST_GUID': '6b0f3c1e-5a8d-4f2b-9c7e-2d1a4e8b7f30',
      'IP_RELEASE_TAG': 'app-v',
    });
    expect(kKeychainService, isNull);
    expect(WindowsAutoStart.name, 'intelligent-position');
    expect(kAppVersion, find('pubspec.yaml', r'^version:\s*([0-9.]+)'));
    expect(find('windows/installer/ip_app.iss', r'^AppId=\{\{([0-9A-F-]+)\}'), '6F1C2B7E-4A3D-4C59-9E2B-8D1F0A6C3E51');
  }, skip: kPersonal);

  test('桌面版：身份全部来自 personal.env，没有一样和 ToB 相同', () {
    final env = personal();
    expect(identity, {
      for (final key in ['IP_NAME', 'IP_NAME_EN', 'IP_FILE_NAME', 'IP_WINDOWS_TOAST_GUID', 'IP_RELEASE_TAG'])
        key: env[key],
      'linux': env['IP_APP_ID'],
      'windows': env['IP_APP_ID'],
    });
    expect(kKeychainService, env['IP_APP_ID']);
    expect(WindowsAutoStart.name, env['IP_FILE_NAME']);
    expect(kAppVersion, env['IP_VERSION']);
  }, skip: !kPersonal);

  test('界面里的名字跟着语言：中文界面用全名，英文界面只用英文名', () {
    addTearDown(() => appLanguage.value = AppLanguage.zh);
    expect(appName, kProductName);
    appLanguage.value = AppLanguage.en;
    expect(appName, kProductNameEn);
  });

  test('personal.env 写得对，和 ToB 的不重', () {
    final env = personal();
    expect(env.keys, {
      'IP_PRODUCT',
      'IP_NAME',
      'IP_NAME_EN',
      'IP_FILE_NAME',
      'IP_APP_ID',
      'IP_WINDOWS_APP_GUID',
      'IP_WINDOWS_TOAST_GUID', //
      'IP_VERSION', 'IP_RELEASE_TAG',
    });
    expect(env['IP_FILE_NAME'], matches(RegExp(r'^[A-Za-z][A-Za-z0-9-]*$')));
    expect(env['IP_APP_ID'], matches(RegExp(r'^[a-z][a-z0-9]*(\.[a-z][a-z0-9]*)+$')));
    // 按大小写不敏感比：Windows、macOS 的文件夹和 .deb 的包名分不出大小写。
    final tob = {
      'intelligent-position',
      'dev.intelligent_position.ip_app',
      'dev.intelligentposition.ipapp',
      'intelligentposition.ipapp',
      '6f1c2b7e-4a3d-4c59-9e2b-8d1f0a6c3e51',
      '6b0f3c1e-5a8d-4f2b-9c7e-2d1a4e8b7f30',
      'app-v',
    };
    expect({for (final v in env.values) v.toLowerCase()}.intersection(tob), isEmpty);
    // 内核里写的版本号要一样，不一样时 App 拒绝连。
    expect(
      find('../../rust/crates/ip-server/src/desktop/mod.rs', r'^pub const VERSION: &str = "([^"]+)";'),
      env['IP_VERSION'],
    );
    expect(
      File('../../.github/workflows/desktop-release.yml').readAsStringSync(),
      contains('"${env['IP_RELEASE_TAG']}*"'),
    );
  });
}
