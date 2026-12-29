// 主机列表和设备令牌放系统的安全存储（apps-plan 9.3）：iOS、macOS 钥匙串，Android Keystore 加密，
// Windows 凭据管理，Linux 的 Secret Service。主机列表一开始就按列表存（Q-9），界面先只用第一台。

import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'host.dart';
import 'l10n/l10n.dart';
import 'product.dart';

/// 键值存储。测试里换成内存里的。
abstract class SecretStore {
  Future<String?> read(String key);
  Future<void> write(String key, String value);
  Future<void> delete(String key);
}

/// 安全存储用不了时给人看的话。Linux 上多半是没有 Secret Service，写明装什么；[what] 说这次受影响的是什么。
String storageProblem(String what, Object error) {
  final hint = defaultTargetPlatform == TargetPlatform.linux
      ? tr('这台电脑上可能没有密钥环服务：装上 GNOME 钥匙串（gnome-keyring）或 KWallet，重新登录后再试。')
      : '';
  return '$what${hint.isEmpty ? '' : '\n$hint'}\n$error';
}

class SystemSecretStore implements SecretStore {
  SystemSecretStore()
    : _storage = FlutterSecureStorage(
        // macOS 用普通的登录钥匙串：数据保护钥匙串要“钥匙串共享”权限和描述文件，没签名的 App 用不了。
        mOptions: Platform.isMacOS
            ? const MacOsOptions(
                accountName: kKeychainService ?? AppleOptions.defaultAccountName,
                usesDataProtectionKeychain: false,
              )
            : MacOsOptions.defaultOptions,
      );

  final FlutterSecureStorage _storage;

  @override
  Future<String?> read(String key) => _storage.read(key: key);

  @override
  Future<void> write(String key, String value) => _storage.write(key: key, value: value);

  @override
  Future<void> delete(String key) => _storage.delete(key: key);
}

class MemorySecretStore implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// “本机”模式的模型 key：环境变量名 → 值，启动内核时经环境变量交给它（docs/ip/desktop.md 4.1），不写进配置文件。
/// 在引导页和“设置 → 通用”里填（lib/src/ui/model_form.dart）。
class ModelKeyStore {
  ModelKeyStore(this._secrets);

  final SecretStore _secrets;

  static const _key = 'local.model_env';

  /// 安全存储用不了、人选了“这次先用”时只放在内存里，关了 App 就没了；绝不改存明文。
  Map<String, String>? _session;

  /// 没存过时为空；安全存储读不出来时抛错，不当成没填。
  Future<Map<String, String>> load() async {
    if (_session case final env?) return env;
    final text = await _secrets.read(_key);
    return text == null ? {} : (jsonDecode(text) as Map).cast<String, String>();
  }

  /// 存好后再读回来核对一遍；存不进去时抛错。
  Future<void> save(Map<String, String> env) async {
    final text = jsonEncode(env);
    await _secrets.write(_key, text);
    if (await _secrets.read(_key) != text) throw StateError(tr('系统的安全存储写不进去'));
    _session = null;
  }

  /// 只在这次用，不存。
  void useOnce(Map<String, String> env) => _session = env;
}

/// 配对过的一台主机。令牌另外存，不在这里。
class HostEntry {
  const HostEntry({required this.address, required this.deviceName, this.trusted = false});

  factory HostEntry.fromJson(Map<String, dynamic> j) => HostEntry(
    address: HostAddress.parse(j['address'] as String),
    deviceName: j['device_name'] as String? ?? '',
    trusted: j['trusted'] as bool? ?? false,
  );

  final HostAddress address;

  /// 主机给这台设备起的名字，消息和审批按它署名。
  final String deviceName;

  /// 人勾过“我信任这个网络”（明文连局域网地址时要）。
  final bool trusted;

  Map<String, dynamic> toJson() => {'address': address.text, 'device_name': deviceName, 'trusted': trusted};
}

class HostStore {
  HostStore(this._secrets);

  final SecretStore _secrets;

  static const _hostsKey = 'hosts';
  static String _tokenKey(HostAddress a) => 'token:${a.text}';

  Future<List<HostEntry>> hosts() async {
    final text = await _secrets.read(_hostsKey);
    if (text == null) return [];
    try {
      return [for (final e in jsonDecode(text) as List) HostEntry.fromJson(e as Map<String, dynamic>)];
    } catch (_) {
      return [];
    }
  }

  Future<String?> token(HostAddress address) => _secrets.read(_tokenKey(address));

  /// 先确认安全存储写得进去、读得回来，再去用一次性的配对码（D-34 的做法）。
  Future<void> probe() async {
    const key = 'probe';
    await _secrets.write(key, 'ok');
    final back = await _secrets.read(key);
    await _secrets.delete(key);
    if (back != 'ok') throw StateError(tr('系统的安全存储写不进去'));
  }

  /// 存下一台主机和它的令牌，放在列表最前面（当前用的那台）。
  Future<void> save(HostEntry entry, String token) async {
    await _secrets.write(_tokenKey(entry.address), token);
    final list = (await hosts()).where((h) => h.address != entry.address).toList()..insert(0, entry);
    await _secrets.write(_hostsKey, jsonEncode([for (final h in list) h.toJson()]));
  }

  /// 删掉一台主机和它的令牌。
  Future<void> forget(HostAddress address) async {
    await _secrets.delete(_tokenKey(address));
    final list = (await hosts()).where((h) => h.address != address).toList();
    await _secrets.write(_hostsKey, jsonEncode([for (final h in list) h.toJson()]));
  }
}
