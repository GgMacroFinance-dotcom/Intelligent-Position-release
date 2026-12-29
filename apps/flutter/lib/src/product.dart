// 这份代码出两个各自独立的产品（docs/ip/desktop.md 4.5）：
//   - ToB 的 App（手机和电脑），连主机用。直接用 flutter 编出来的就是它，身份是下面的默认值。
//   - 桌面版（ToC），带着自己的内核。用 tool/personal.sh 编，身份全部来自 product/personal.env。
// 两个能装在同一台电脑上：凡是系统按名字或标识认 App 的地方，都从这里取，不要另外写死。

/// 是不是桌面版（ToC）。只有它带内核、有“本机”模式。
const kPersonal = String.fromEnvironment('IP_PRODUCT') == 'personal';

/// 给人看的名字，系统里显示它；界面里用 l10n.dart 的 `appName`，跟着界面语言。
const kProductName = String.fromEnvironment('IP_NAME', defaultValue: 'intelligent-position');
const kProductNameEn = String.fromEnvironment('IP_NAME_EN', defaultValue: 'intelligent-position');

/// 只有英文字母、数字和连字符的名字：注册表的值、数据目录用它。
const kProductFileName = String.fromEnvironment('IP_FILE_NAME', defaultValue: 'intelligent-position');

/// 应用标识。ToB 的 App 在各系统上写法不一样，历史如此，发布过了不能改。
const _appId = String.fromEnvironment('IP_APP_ID');
const kLinuxAppId = _appId == '' ? 'dev.intelligent_position.ip_app' : _appId;
const kWindowsAppId = _appId == '' ? 'IntelligentPosition.IpApp' : _appId;

/// 点系统通知时 Windows 靠它找回 App，固定不变；换了它，旧通知点了就打不开 App。
const kWindowsToastGuid = String.fromEnvironment(
  'IP_WINDOWS_TOAST_GUID',
  defaultValue: '6b0f3c1e-5a8d-4f2b-9c7e-2d1a4e8b7f30',
);

/// macOS 钥匙串条目的服务名。所有用同一个插件的 App 默认都叫一个名字，会互相看见，所以桌面版用自己的；
/// ToB 的 App 留着插件的默认值（null），改了就读不到老用户存的令牌。
const String? kKeychainService = _appId == '' ? null : _appId;

/// 版本号。ToB 的和 pubspec.yaml 一样；桌面版的和它带的内核（`desktop::VERSION`）一样。`product_test.dart` 查。
const kAppVersion = String.fromEnvironment('IP_VERSION', defaultValue: '0.8.2');

/// GitHub Release 的标签是它加版本号，查新版只认自己的。
const kReleaseTag = String.fromEnvironment('IP_RELEASE_TAG', defaultValue: 'app-v');
