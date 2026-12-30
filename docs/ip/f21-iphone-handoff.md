# F-21 · iPhone TestFlight 锁屏推送验收

跟踪 [#137](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/137) 和 [#140](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/140)。**仍待实体 iPhone 确认锁屏通知正文与点击结果，推送路径另需工程师独立复核。**

## 已有证据（2026-12-30）

| 检查 | 能确认的结果 |
| --- | --- |
| Android | [#162](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/162) 记录了 2026-12-02 在实体 Android 上收到锁屏推送。iPad 反馈单列，不能代替 iPhone。 |
| TestFlight 上传 | [app-v0.8.2 的 iOS 作业](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/49304208706/job/151704196028) 显示归档、上传成功。[对应工作流](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/blob/252f06ca17bca011e5fc3d59c70b93564f06360c/.github/workflows/app-release.yml) 使用 run number 6，版本配置为 0.8.2，导出时关闭自动改号。验收前以手机 TestFlight 显示的版本和构建号为准。 |
| 后续构建 | [12 月 27 日第一次](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52105597808)和[第二次](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52190763074)均跳过 iOS 上传。上传记录不能证明构建已向某个测试组开放或设备已安装。 |
| 中转 | 主机与中转服务运行中，HTTPS 健康检查通过。APNs 已启用，使用正式环境，主题与 Runner 的 Bundle ID 一致。这些检查没有发通知。 |
| 源码 | 主应用和通知扩展都声明推送专用钥匙串分组。源码里的开发签名设置不能证明最终分发包的授权。自动测试覆盖通知改写、点击去向和去重。 |
| 客户端订阅 | 旧逻辑在登记未完成时关闭或忘记主机，迟到结果可能恢复订阅。修复后，未发出的登记失效，已发出的订阅按顺序退订。模拟通道覆盖这些次序。0.8.2 (6) 上传早于本次修复，修复本身需在包含该提交的新包上回归。 |

## 真机步骤

1. 打开 [TestFlight](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview/)，确认安装的是本项目的 iPhone 测试包。记录设备类型、iOS 版本、App 版本及括号中的构建号。不要贴 Apple 账号、设备标识、令牌、配对码、推送 URL 或密钥。
2. 用独立测试设备身份连接测试主机。在 iOS 设置里确认允许通知、锁定屏幕可见。检查[预览设置](https://support.apple.com/guide/iphone/change-notification-settings-iph7c3d96bab/ios)、专注模式和定时摘要。在 App 的“设置 → 通知”核对“锁屏推送”、通知级别、静音和内容预览。保留原有隐私偏好。
3. 由持机人确认目标设备和测试时段，只对该设备使用无业务含义、带唯一标记的测试内容。普通回到主屏幕后锁屏，等前台状态失效。不要把手动强制退出作为基线，单独记录强退、设备重启等场景。先核实通知经过远程推送路径，避免把仍连着主机时弹出的本地通知算成 APNs 送达。
4. 逐项记录下表。锁屏上被系统隐藏预览时，先按原有设置通过面容或密码验证后查看，再点通知。若只出现“有一条新通知”，只能记为兜底。看见正确的测试标记和正文，才能确认该条解密改写。APNs 接受、中转健康、设备订阅开启都不能单独判通过。
5. 用新的构建复验开关竞态，恢复原通知设置并清理测试订阅。验收后同步本页、[App 计划](apps-plan.md)、[待办](backlog.md)和客户端验证记录。测试包构建、环境或命中设备不明确时保持待验。

| 场景 | 通过条件 | 本轮设备观察 |
| --- | --- | --- |
| 锁屏接收与解密 | 唯一测试标记与解密后的标题、正文相符，仅一条通知 | 待验 |
| 打开会话 | 点击后进入测试会话，冷启动也能进入 | 待验 |
| 在别处处理 | 另用一条测试事件，保留原通知不点击。处理后旧通知撤下或替换，观察是否静默 | 待验 |
| 无会话通知 | 点击后打开待办，不错进其他会话 | 待验 |
| 关闭、重开 | 关闭后主机移除该设备订阅。再次开启后仅一条有效订阅，收到新标记 | 待验 |
| 重启后首次解锁前 | 如能测试，记录是否显示兜底。首次解锁后用新的测试标记复查正文 | 待验 |

## 实现与历史记录

中转对 APNs 按 iOS 的需要发：`mutable-content: 1` 的通知，标题“intelligent-position”、正文“有一条新通知”是解不开时的兜底，密文放在 `userInfo["ip"]`（标准 base64，带填充），`apns-collapse-id` 是主机的 `Topic`（由标签算出），`apns-priority` 10 是“要我处理的”、5 是其余的。

### iPhone 客户端

- **Dart**：`lock_push.dart` 的 `NativePushChannel`（原来的 `AndroidPushChannel`）两个平台共用，iPhone 的 `platform` 是 `apns`。方法通道 `ip/push`：`available`、`registration`（`{token, p256dh, auth}`，令牌是小写十六进制）、`reset`、`takeTapped`；原生调 Dart 的 `tapped`、`tokenChanged`。
- **App（`ios/Runner/`）**：`AppDelegate.swift` 在启动时把自己设成通知中心的代理（flutter_local_notifications 的说明也要这一步；之前没设，照插件的代码 F-16 的本地通知在 iPhone 上点了收不到回调，没在真机上试过），锁屏推送的通知自己处理，其余的经 `super` 交给插件。`IpPush.swift`：`registerForRemoteNotifications`，等令牌最多 30 秒；锁屏推送开着时每次启动重新要一次，令牌变了调 `tokenChanged`；点通知时 App 还没起来就先存着等 `takeTapped`。App 在前台时到的推送不弹（和 F-16 一样）。
- **共用（`ios/Shared/`，App 和通知扩展都编进去）**：`WebPushCrypto.swift` 照 RFC 8291 解密（CryptoKit，和 `WebPushCrypto.kt` 同一套逻辑），`alertId` 和 Dart 的一样；`PushKeychain.swift` 存私钥（32 字节）和 `auth`（16 字节），放在钥匙串分组 `<Team ID>.dev.intelligentposition.ipApp.push`，属性是“首次解锁后、只在这台设备”；Team ID 运行时从钥匙串读出来（探测项落在哪个分组），不用在构建设置里写；`PushNotice.swift` 是改写后的通知长什么样、怎么认出同一件事。
- **通知扩展（`ios/NotificationService/`，target `NotificationService`，Bundle ID `dev.intelligentposition.ipApp.NotificationService`）**：解开后改写标题、正文，`threadIdentifier` 用 `thread_id`，`userInfo` 记下对话和标签；解不开、超时显示兜底。iOS 不让通知扩展什么都不显示，所以 `silent` 是撤掉同一件事的旧通知（App 自己弹的按 `alertId` 的十进制 id，之前的推送按记下的标签），再显示一条不响铃、不亮屏（`interruptionLevel = .passive`）的；同一件事已经显示过时（App 在后台还连着时弹过），新到的推送撤掉那条、自己不响铃。
- **权利**：`Runner/Runner.entitlements` 是 `aps-environment`（`development`）和两个钥匙串分组（第一个是 App 自己的，主机令牌照旧只有 App 读得到；第二个和扩展共用）；`NotificationService/NotificationService.entitlements` 只有共用分组。工程文件里 Runner 依赖并嵌入扩展（“Embed Foundation Extensions”在“Thin Binary”之前）。

### 早期验证（2026-11-22）

- Swift 的解密测试（`RunnerTests/WebPushCryptoTests.swift`，6 个，用 RFC 8291 附录 A 的例子，和 `WebPushCryptoTest.kt` 同一组数）：2026-11-22 在 Linux 容器里用 Swift 6.0.3 和 swift-crypto（接口和 CryptoKit 一样）跑过，全过。钥匙串、通知扩展、AppDelegate 这些只有苹果平台才有的代码在 Linux 上编不了。
- CI 的 `flutter-ios` 工作流（`.github/workflows/flutter-ios.yml`，改到 `apps/flutter/ios/` 时在 macOS 上跑）：`flutter build ios --debug --no-codesign`、`flutter build ios --debug --simulator`，在模拟器上跑 `WebPushCryptoTests` 和 `PushNoticeTests`。2026-11-22 第一次跑（#50）：两种都编过，8 个全过。
- `flutter test`：`NativePushChannel` 的方法通道约定用模拟的原生端测过。

### 签名与部署前提

1. 苹果开发者后台：建 App ID `dev.intelligentposition.ipApp`（打开 Push Notifications、Keychain Sharing）和 `dev.intelligentposition.ipApp.NotificationService`（Keychain Sharing）；建一把 APNs 的 `.p8` 签名密钥。用 Xcode 的自动签名时这些大多会自动建。
2. Xcode 打开 `apps/flutter/ios/Runner.xcworkspace`，给 `Runner` 和 `NotificationService` 两个 target 选团队。不要把团队 ID 提交进仓库（`DEVELOPMENT_TEAM` 留在本地）。
3. 中转：`IP_RELAY_APNS_KEY_FILE`、`IP_RELAY_APNS_KEY_ID`、`IP_RELAY_APNS_TEAM_ID`、`IP_RELAY_APNS_TOPIC=dev.intelligentposition.ipApp`；开发版 App 要 `IP_RELAY_APNS_SANDBOX=1`（或者另起一个）。主机的 `ip.yaml` 把中转的域名写进 `push.hosts`。
