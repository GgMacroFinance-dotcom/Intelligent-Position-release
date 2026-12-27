import Foundation

/// 0.8.2 和更早的版本开着 App Sandbox，窗口位置存在 App 自己的容器里。去掉 App Sandbox 后
/// 系统改读 `~/Library/Preferences`，这里在第一次打开时把旧的位置搬过来（docs/ip/desktop.md 4.4）。
///
/// 主机列表、设备令牌、界面语言和皮肤都在登录钥匙串里，不在容器里，不用搬。
/// 旧容器原样留着：退回旧版本时还能用。
enum SandboxMigration {
  static let doneKey = "IPSandboxMigrated"
  static let keys = ["NSWindow Frame IPMainWindow"]

  static func run() {
    // 还在沙箱里（比如测试拿旧权限签名）时，主目录就是容器，没有东西要搬。
    guard ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] == nil,
      let id = Bundle.main.bundleIdentifier
    else { return }
    let old = FileManager.default.homeDirectoryForCurrentUser
      .appendingPathComponent("Library/Containers/\(id)/Data/Library/Preferences/\(id).plist")
    migrate(from: old, to: .standard)
  }

  /// 只搬 `keys` 里的，新位置已经有值的不覆盖。读不到旧文件也记成搬过：
  /// 最多是窗口回到默认位置，不值得每次打开都去碰一遍旧容器（系统可能为此弹授权框）。
  static func migrate(from plist: URL, to defaults: UserDefaults) {
    guard !defaults.bool(forKey: doneKey) else { return }
    defaults.set(true, forKey: doneKey)
    guard let old = NSDictionary(contentsOf: plist) else { return }
    for key in keys where defaults.object(forKey: key) == nil {
      if let value = old[key] { defaults.set(value, forKey: key) }
    }
  }
}
