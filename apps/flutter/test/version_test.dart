// App 和内核用同一个版本号（docs/ip/desktop.md 4.2）：安装包里两边不一致时 App 拒绝连接。

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/version.dart';

void main() {
  test('pubspec.yaml、rust/Cargo.toml 和 App 里写的版本一样', () {
    String find(String path, String pattern) =>
        RegExp(pattern, multiLine: true).firstMatch(File(path).readAsStringSync())!.group(1)!;
    expect(find('pubspec.yaml', r'^version:\s*([0-9.]+)'), kAppVersion);
    expect(find('../../rust/Cargo.toml', r'^version = "([^"]+)"'), kAppVersion);
  });
}
