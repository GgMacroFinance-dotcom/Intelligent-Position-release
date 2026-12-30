# 各平台 App（Flutter）

这份代码出两个独立的产品：ToB 的 App（连主机用，直接用 `flutter` 编）和桌面版（ToC，自带内核，用 `tool/personal.sh` 编），身份怎么分见 [`desktop.md`](../../docs/ip/desktop.md) 4.5。下面没写明的都是两边共有的。

intelligent-position 的 App，一份 Dart 代码出 Android、iOS、macOS、Windows、Linux 五个平台。连用户自己的主机（`ip serve`），在手机和电脑上处理待办、和数字员工对话。为什么用 Flutter、和网页控制台是什么关系（原来的 Tauri 桌面 App 2026-12-02 删了），见 [`docs/ip/apps-plan.md`](../../docs/ip/apps-plan.md) 第 9 节；推进清单是 backlog F-13 起。

现在能做的（F-13 到 F-17、F-22、F-28）。桌面和手机是同一套天穹外壳：协调员是中间的太阳，员工是绕着它转的行星，左上角是待办，底栏有连接状态、新建 Bot 和“面板”。点行星或“面板”打开三栏浮空窗：左栏是待办、对话、任务、岗位和员工列表，中间是内容，右栏是员工详情和高级设置。设置在底栏左边的头像按钮里。

- **手机排布**（F-28）：手机竖屏（宽度小于 600）用同一套外壳和功能，只是排法不同：轨道竖向拉开、星球和太阳收小，待办放在刘海下面，底栏一行，让开刘海和底部横条；三栏窗只留中间一栏，左栏从顶栏的“☰”拉出抽屉，右栏从底下升起，往下拉或点外面收起；对话先列表后正文；设置整屏显示，先选页再进去。手指拖行星换轨道，双指捏合改重要度，长按看名字。原来的待办、星图、对话、任务、岗位五页和“我”页已经去掉，功能都在面板和设置里。手机横屏（宽度 600 以上）照桌面排，还没专门调过。

- **连接主机**：填主机地址和 6 位配对码，或者直接粘贴控制台给的配对链接。先请人确认主机地址再配对；明文连局域网地址（不是 HTTPS、不是 Tailscale 的 `*.ts.net`、不是本机）要勾“我信任这个网络”。配对拿到的设备令牌放系统的安全存储。
- **待办**：员工提问、等你决定的审批卡片（选项整行可点）、受阻的任务（显示受阻原因、执行对话和派活对话，状态能直接改），“最近 7 天”完成的任务和新报告。底栏“面板”上的角标是待决定的卡片加受阻的任务。
- **看报告**（F-14）：员工写在工作目录 `reports/` 下的报告，手机上整页、宽屏上浮层，按 Markdown 显示。消息、任务结果、报告里提到的 `reports/<文件名>.md` 都能点开。
- **星图**（F-22）：照维护者给的 Obsidian 图谱样稿，背景是星空。幕僚长（协调员）是中心的太阳，其他员工是八大行星和知名恒星；离太阳越近越紧急，图标越大越重要。这张星图后来换成了上面的天穹外壳（F-23），原来单独的星图页在 F-28 去掉了；为什么在这条轨道上、为什么这么大，现在在员工面板右栏的“概况”里。紧急度和重要度怎么算见 [`apps-plan.md`](../../docs/ip/apps-plan.md) 9.7。
- **进度和“接下来要你看的”**（F-24）：主机有进度表（`list_progress`）时，星图上每位员工头顶一根细进度条：估得出的画比例，在做的随时间往预计做完的时刻走（最多 95%）；估不出的画来回走的一小段；在等你、受阻、停着的换颜色、不动。悬停或点开时写“60% · 约 3 分钟”；点开的气泡（手机）和员工面板“在做什么”（桌面）里列手上每件事的进度、步数、预计时刻和主机写的估算依据。待办页（手机）在等你处理的事后面列“接下来要你看的”，桌面待办在红绿灯上面列最近 4 项：主机估出的、要人看的时间点按时刻排（“现在”“马上”“约 14:20–14:35”），可能性低于 1 的标“可能 67%”，按花费速度外推的标“按速度估”，点了去那个对话；别处已经列了的（员工提问、验收卡片、受阻的任务、等你分派的消息，桌面上还有过期和快到期的任务）不重复。岗位开了“员工自报计划”（m2-spec D-45）时，“手上的事”还列出员工的计划：做完的打勾、正在做的标三角、要你拍板的标出来；时间轴里的“计划里要你拍板”标“员工自己说的”。改岗位的框里能开关这一项。员工走一步、一轮开始或结束、任务或卡片变了以后隔 1 秒重拉，没有事件时每分钟也拉一次。旧主机没有这个请求时都不显示。
- **对话**：对话列表、历史、发消息（选员工或自动分派）、员工的流式回复，员工回复按 Markdown 显示（表格横向滚动，不加载图片，链接只用系统浏览器开 http、https、mailto），工具调用和摘要折叠显示。对话顶上提示这个对话进不进岗位记忆，“管理”权限的设备能关掉、重新打开（和控制台一样）。宽屏上列表和对话并排，窄屏上点开对话推进新的一屏。桌面上 Enter 发送、Shift+Enter 换行。
- **任务**（F-15）：未完成和已结束的任务，状态能直接改；新建任务（标题、说明、负责人、截止日期），过期的标出来。
- **岗位**（F-15）：今天的模型费用合计和提示词缓存命中率；每个岗位的模型、今天花费对比每日预算、缓存命中、员工（点了和他开新对话）、最近的报告。
- **设置**：连的主机、设备名、权限、协议版本；这台设备的通知设置；断开并忘掉这台主机。
- **管理**（F-18，只给“管理”权限的设备，在设置里）：**设备**页添加设备（6 位配对码、二维码、配对链接）、改名、改权限、吊销；**定时任务**页看下次和上次运行，立即运行一次；**记忆**页按岗位改决策者笔记和岗位记忆摘要，删更正，抹掉、关掉对话的记忆，清空；**路由规则**页试一试、采纳或忽略规则草案、编辑整套规则（条件、交给谁、顺序、语义匹配、兜底）。
- **系统通知**（F-16）：App 不在前台（手机切到别的 App、桌面窗口没有焦点）时，主机发来的通知弹成系统通知，同一件事的新通知替换旧的，在别处处理过了就撤掉；点通知去那个对话，没有对话的去待办。通知哪些事、带不带预览、静音、按岗位关，在设置的“通知”页改，存在主机上（和控制台“设备与通知”页是同一份设置）。连上主机后才向系统要通知权限。手机锁屏、App 被系统关掉以后要靠下面的锁屏推送。
- **桌面托盘**（F-17，macOS、Windows、Linux）：关窗口只是藏到托盘，连接不断，照样弹通知；从托盘菜单“退出”才真的退出。托盘提示“N 件待办”，macOS、Linux 图标旁边再显示数字。托盘菜单里勾“开机启动”：Linux、Windows 开机后只在托盘里，不弹窗口；macOS 要 13 以上，在“系统设置 > 通用 > 登录项”里也能关。点托盘图标、点通知、再打开一次 App 都把开着的那个窗口叫出来，不另起一个。Linux 的托盘要桌面支持 AppIndicator（GNOME 要装 AppIndicator 扩展）。
- **本机模式**（G-4，只在桌面版里有，还没发布）：第一次打开选“在这台电脑上用”，App 拉起随包带的内核 `ip desktop` 当子进程，自己连上，不用配对；内核意外退出时自动重启一次，再退出就显示原因、“重启”和“打开日志”；托盘“退出”等内核停好才退，App 崩了内核也会跟着退。约定见 [`desktop.md`](../../docs/ip/desktop.md) 4.1。ToB 的 App 没有这个入口。
- **引导页**（G-5，和本机模式一起）：第一次用本机模式分三步：选模型、填 key，可以“试一下”；导入 I.P. 包，可以跳过；进和协调员的对话。没导入时各页显示“还没有数字员工”和导入入口。导入先预览、再由人确认，写完重启内核。对着真内核走一遍的测试是 `integration_test/onboarding_real_kernel_test.dart`，怎么跑写在文件开头。
- **扫码配对**（F-19，Android、iOS、macOS）：“连接主机”页点“扫配对二维码”，扫控制台或 App“设备”页上的码，扫到后和手填一样先确认主机再配对。相机画面在本机解码（纯 Dart 的 zxing2），不用谷歌的 ML Kit。第一次扫时系统会要相机权限。
- **工具页**（G-10，只在本机模式有）：“设置 → 工具”列出导入的 I.P. 包还缺哪些工具，用户自己接 MCP 服务器：网上的服务，或者这台电脑上的程序。先试连，再选给哪些岗位、交出哪些工具，存好后重启内核。岗位和员工页上标“缺工具：…”，点了就到这一页。规则见 [`desktop.md`](../../docs/ip/desktop.md) 7.3
- **锁屏推送**（F-21，Android 和 iPhone）：App 被系统关掉、手机锁屏以后也能收到通知。连上主机、有了通知权限后，App 向推送中转（`rust/crates/ip-relay`）登记系统的推送令牌（Android 是 FCM，iPhone 是 APNs）和这台手机自己的 Web Push 公钥，再把中转给的地址告诉主机；主机照旧发加密的 Web Push，中转原样转给 FCM 或 APNs，手机用自己的私钥解开，中转看不到内容。Android 由原生代码（`android/app/src/main/kotlin/…/IpPush.kt`）解密、弹通知，“已在别处处理”直接撤掉原来那条。iPhone 由通知扩展（`ios/NotificationService/`）解密、改写苹果送来的通知，解不开时显示“有一条新通知”；App 在后台还连着时自己弹过的同一件事，推送到了只替换、不再响铃；“已在别处处理”撤掉原来那条，换成一条不响铃、不亮屏的（iOS 不让通知扩展什么都不显示）。设置里“这台设备的通知”里有“锁屏推送”开关，关掉会删掉主机上的订阅和手机上的密钥。Android 要谷歌 Play 服务；构建时没给推送参数、iPhone 版没用开发者账号签名（见下）就没有这个功能。
- 断线自动重连（500 毫秒起翻倍，最多 8 秒），带上次的事件序号让主机补发断开期间的事件；补不上就整个重新拉。App 从后台回到前台时马上重连。主机吊销了这台设备（401）时不再重连，提示重新配对。

还没有的（按顺序做，见 backlog）：锁屏推送还没用真的 Firebase、APNs、推送中转在真手机上收过（F-21 之六）。

## 锁屏推送的构建参数（F-21）

Firebase 的配置和推送中转的地址不放进仓库，构建 Android 版时给：

```sh
flutter build apk --release \
  --dart-define=IP_PUSH_RELAY=https://push.example.com \
  -PIP_FCM_APP_ID=1:1234567890:android:abc -PIP_FCM_API_KEY=… \
  -PIP_FCM_PROJECT_ID=ip-demo -PIP_FCM_SENDER_ID=1234567890
```

`-P` 的四项也可以用同名的环境变量给，值在 Firebase 控制台“项目设置”里这个 Android 应用下面（包名 `dev.intelligent_position.ip_app`）。都没给时 App 照常能用，只是“锁屏推送”开关是灰的。主机的 `ip.yaml` 要把中转的域名写进 `push.hosts`（m2-spec D-35）。

iPhone 版的中转地址同样用 `--dart-define=IP_PUSH_RELAY=…` 给，推送要用维护者的苹果开发者账号签名：在 Xcode 里给 `Runner` 和 `NotificationService` 两个 target 选团队，自动签名按 `ios/Runner/Runner.entitlements`、`ios/NotificationService/NotificationService.entitlements` 开推送和钥匙串共享（私钥放在 App 和通知扩展共用的钥匙串分组里）。Bundle ID 是 `dev.intelligentposition.ipApp`，中转的 `IP_RELAY_APNS_TOPIC` 填它。开发版签名（`aps-environment` 是 `development`）只收苹果测试环境的推送，要连 `IP_RELAY_APNS_SANDBOX=1` 的中转；打 App Store、TestFlight 包时 Xcode 按发布用的描述文件换成 `production`，连不带这一项的中转。没签名的构建（`--no-codesign`、模拟器上不选团队）“锁屏推送”开关是灰的。改 Bundle ID 时两个 `.entitlements` 和 `ios/Shared/PushKeychain.swift` 的 `groupSuffix` 一起改。

```sh
flutter build ios --release --dart-define=IP_PUSH_RELAY=https://push.example.com
```

解密的单元测试（RFC 8291 的例子、和 Dart 那边同样的通知 id）。iPhone 版的在模拟器上跑，要 Xcode（CI 的 `flutter-ios` 工作流在改到 `ios/` 时跑）：

```sh
flutter build ios --simulator --debug
xcodebuild test -workspace ios/Runner.xcworkspace -scheme Runner -destination 'platform=iOS Simulator,name=iPhone 16' \
  -only-testing:RunnerTests/WebPushCryptoTests -only-testing:RunnerTests/PushNoticeTests
```

Android 版的在 JVM 上跑，要 Android SDK：

```sh
cd android && ./gradlew :app:testDebugUnitTest
```

## 协议类型从 Rust 生成（F-20）

Rust 的协议类型由 ts-rs 导出成 `rust/web/src/types/*.ts`，`tool/gen_protocol.dart` 再把它们生成成 `lib/src/protocol/wire.dart`（不要手改）。改了 Rust 的协议类型时：

```sh
cd rust && cargo test          # 重新导出 .ts
cd ../apps/flutter && dart run tool/gen_protocol.dart
```

两份生成结果都要提交，CI 两边都会查。`models.dart`、`router.dart` 先用 `wire.dart` 解析，再转成界面用的样子，`client.dart` 发的请求也用 `wire.dart` 的 `Request` 拼，所以 Rust 改了字段、重新生成后，用到的地方会编不过；少了协议里必有的字段会报错，不悄悄补默认值。`number` 生成成 `num`（TS 里分不出整数和小数）；认不出的枚举值落到 `unknown`，认不出的那一种落到 `XxxUnknown`，主机比 App 新时不会解析失败。

## 桌面交互验证

本轮在 Linux 用假主机跑过 53 个 Flutter 测试，包含跨断点保留草稿、从待办打开会话和星图手势。macOS 窗口的两项 XCTest 和真触控板手感仍待 Mac 验证。

- 打开面板里的一条对话并输入草稿，将窗口从 1280 拖窄到手机宽度再拉回，当前会话和草稿都应保留；手机宽度下左上角的返回回到对话列表。从待办点“查看对话”也应直接看到正文。
- 星图上双指移动应平移，捏合和鼠标滚轮应以指针所在的位置缩放。Dart 回归测试使用合成的指针事件。真机验收时，在同一颗天体旁连续平移、捏合再反向缩放。
- Mac 第一次打开时目标内容区为 1120 × 760 点，以屏幕可用空间为限。移动并调整大小后用 ⌘Q 退出，再打开应回到原位置；拔掉外接屏后应能找到标题栏。安装好 Flutter 和 Xcode 后，在本目录执行 `flutter build macos --debug`，再执行 `xcodebuild -workspace macos/Runner.xcworkspace -scheme Runner -configuration Debug -destination 'platform=macOS' test`，可运行使用独立窗口保存名的 AppKit 测试。

## 和主机怎么连

- 主机要配 `auth_token_env`（设备配对要它），在主机上运行 `ip device pair --config ip.yaml --name <设备名>`，或者在控制台“设备”页点“添加设备”，拿到 6 位配对码（2 分钟内有效，只能用一次）。
- App 用 `POST /pair` 换这台设备专属的令牌（m2-spec D-30），之后 `/ws` 用 `Authorization: Bearer` 带令牌，不放进地址。原生 App 不带 `Origin`，主机按非浏览器客户端处理，主机那边不用改配置。
- 新配对的设备是“日常”权限（m2-spec D-31），消息和审批按设备名署名。
- 令牌存在哪：iOS、macOS 钥匙串（macOS 用普通的登录钥匙串，不用“钥匙串共享”，没签名也能用；macOS 版 0.8.2 以后不再开 App Sandbox，钥匙串里的东西不受影响，见 [`desktop.md`](../../docs/ip/desktop.md) 4.4），Android 用 Keystore 加密，Windows 凭据管理，Linux 走 Secret Service（GNOME 钥匙串、KWallet 等，要装 `libsecret-1-0`）。

## 代码结构

| 位置 | 内容 |
| --- | --- |
| `lib/src/protocol/models.dart` | `/ws` 协议里 App 用到的类型（界面用的样子），从 `wire.dart` 的生成类型转过来；认不出的事件、帧不抛错 |
| `lib/src/protocol/router.dart` | 路由规则的类型（F-18），可改；进出都经过 `wire.dart` |
| `lib/src/protocol/client.dart` | `/ws` 客户端：hello、请求和回复按 id 配对、事件序号、断线补发、`lagged`、`alert`、`dismiss`、重连退避；和网页控制台的 `client.js` 同一套做法 |
| `lib/src/host.dart` | 主机地址的规整和信任规则、配对链接解析 |
| `lib/src/pairing.dart` | `POST /pair` |
| `lib/src/storage.dart` | 主机列表和令牌放安全存储 |
| `lib/src/qr/` | 扫二维码（F-19）：`decode.dart` 把相机画面转成灰度图再用 zxing2 解，`scanner.dart` 是各平台的相机 |
| `lib/src/notifications.dart` | 系统通知：弹、按标签撤、点开回调（F-16） |
| `lib/src/notification_session.dart` | 前台心跳跟随主机连接，锁屏通知订阅跟随 App 生命周期（F-16、F-21） |
| `lib/src/push/lock_push.dart` | 锁屏推送（F-21）：向推送中转登记、`subscribe_push`、令牌变了换地址、开关；原生那一半：Android 在 `android/app/src/main/kotlin/dev/intelligent_position/ip_app/`（`IpPush.kt` 收 FCM、存密钥、弹通知，`WebPushCrypto.kt` 解密）；iPhone 在 `ios/`（`Runner/IpPush.swift` 要 APNs 令牌、方法通道、点通知，`Shared/` 是 App 和通知扩展共用的解密、钥匙串、通知改写，`NotificationService/` 是通知扩展） |
| `lib/src/desktop/` | 桌面的托盘和窗口（`shell.dart`）、开机启动（`autostart.dart`）（F-17）；只开一个、`--hidden` 在 `linux/runner/`、`windows/runner/` 里，macOS 的开机启动在 `macos/Runner/MainFlutterWindow.swift` |
| `lib/src/desktop/kernel.dart` | “本机”模式的内核子进程（G-4）：找程序和数据目录、握手、看护、退出；界面在 `lib/src/ui/local_page.dart` |
| `lib/src/desktop/model_setup.dart` | 能选的模型提供商、“试一下”的请求和报错、交给内核的环境变量（G-5）；界面在 `lib/src/ui/onboarding_page.dart`、`model_form.dart` |
| `lib/src/ipctx.dart` | 选 I.P. 包时的初步检查（G-5）；界面和没有员工时的空状态在 `lib/src/ui/import_pack.dart` |
| `lib/src/local_tools.dart`、`tool_client.dart` | 用户接的 MCP 服务器怎么存、怎么交给内核，和内核的“工具”接口（G-10）；界面在 `lib/src/ui/tools_page.dart` |
| `lib/src/l10n/` | 界面语言（F-26）：`l10n.dart` 的 `tr()` 把中文原文换成现在的语言，`en.dart` 是英文对照表 |
| `lib/src/app_state.dart` | App 的状态：连接、员工、对话、审批、任务、哪些员工正在处理或上一轮失败 |
| `lib/src/local_task_progress.dart` | 本地任务进度池：没连主机时（演示、测试）派发、例行、完成和解除阻塞，`app_state.dart` 只留门面 |
| `lib/src/star_map.dart` | 星图的数据：谁坐太阳、每位员工的紧急度、重要度、理由和天体 |
| `lib/src/progress.dart` | 进度表（F-24）：`list_progress` 的回复换成界面用的样子，按时间往前推、时刻和可能性的写法、时间轴列哪些 |
| `lib/src/ui/admin/` | “管理”权限才有的页（F-18）：`devices_page.dart` 是设备页，`schedules_page.dart` 是定时任务页，`memory_page.dart` 是记忆页，`rules_page.dart` 是路由规则页 |
| `lib/src/ui/` | 各页（`task_card.dart` 是待办和任务页共用的任务卡片）；`star_map_page.dart` 是星图，`celestial_painter.dart` 画太阳、行星和恒星，`report.dart` 是报告链接和看报告，`progress_bar.dart` 是星球头顶的进度条和“手上的事”，`attention_timeline.dart` 是“接下来要你看的”时间轴 |
| `test/` | 单元测试和界面测试，跑在假主机上（`test/fake_host.dart`） |
| `integration_test/` | 连真主机的端到端测试，不在 CI 跑 |
| `lib/src/protocol/wire.dart` | 从 Rust 生成的协议类型（F-20），`tool/gen_protocol.dart` 生成，不要手改 |
| `tool/gen_protocol.dart` | 从 ts-rs 导出的 `rust/web/src/types/*.ts` 生成 `wire.dart`；`--check` 只查是不是最新的 |
| `tool/check_licenses.dart` | 依赖许可检查 |
| `lib/src/product.dart` | 这次编的是哪个产品：名字、应用标识、版本号、发布标签 |
| `product/personal.env` | 桌面版（ToC）的身份，只写在这里；`product.cmake` 把它读给 Linux、Windows 的工程 |
| `tool/personal.sh` | 编、跑、测桌面版 |
| `tool/package/` | 打桌面版的安装包，和装好以后的检查（G-8） |
| `tool/fake_kernel.dart` | 假内核：照 `desktop.md` 4.1 冒充 `ip desktop`，给本机模式的测试用，不进安装包 |

## 开发

装 Flutter 3.47.9（和 CI 一致，`.github/workflows/flutter.yml` 的 `FLUTTER_VERSION`）。

```sh
cd apps/flutter
flutter pub get
flutter run -d linux        # 或 macos、windows、一台连着的手机、模拟器
```

Linux 上编译要 `libgtk-3-dev`、`libsecret-1-dev`、`libayatana-appindicator3-dev`、`ninja-build`、`clang`、`cmake`；运行要 `libsecret-1-0`、`libayatana-appindicator3-1`。Android 要 Android SDK 和 JDK 17；iOS、macOS 要 Xcode。

本地改了用到的图标后，发布版里图标显示成方框或乱码时，是图标字体的裁剪结果被缓存了：`flutter clean` 后再编（CI 每次从头编，不受影响）。

Android 模拟器里连电脑上的主机用 `http://10.0.2.2:7878`（会让你勾“我信任这个网络”）；真手机建议走 HTTPS 或 Tailscale，见 [`docs/ip/deploy-docker.md`](../../docs/ip/deploy-docker.md)。

## 本机模式怎么试（G-4）

接真的内核 `ip desktop`（要 Rust 工具链）。测试里的模型是假的，跑完引导、对话、批一条命令、打开审核页、退出：

```sh
(cd ../../rust && cargo build --locked -p ip-cli)
OPENIP_KERNEL=$PWD/../../rust/target/debug/ip tool/personal.sh run -d linux
OPENIP_KERNEL=$PWD/../../rust/target/debug/ip tool/personal.sh test integration_test/real_kernel_test.dart -d linux
```

只改界面时用假内核更快，它只有一位员工、回复是固定文字、不调模型：

```sh
dart compile exe -DIP_VERSION=$(tool/package/version.sh) tool/fake_kernel.dart -o /tmp/openip-kernel
OPENIP_KERNEL=/tmp/openip-kernel tool/personal.sh run -d linux
OPENIP_KERNEL=/tmp/openip-kernel tool/personal.sh test integration_test/local_mode_test.dart -d linux
```

加 `FAKE_KERNEL=empty` 看没导入 I.P. 包时的样子；别的毛病见 `tool/fake_kernel.dart` 开头。测试加 `OPENIP_SHOTS=<目录>` 会存每一步的截图。

`OPENIP_KERNEL` 只有调试版认。发布版只认安装目录里的内核。CI 的 `flutter-desktop` 工作流在 Linux、macOS、Windows 上把这几个接内核的测试各跑一遍，并核对没有残留进程。

“工具”页也有一个接真内核的测试（要 python3；模型和 MCP 服务器是测试里起的假的）：

```bash
(cd ../../rust && cargo build --locked -p ip-cli)
OPENIP_KERNEL=$PWD/../../rust/target/debug/ip tool/personal.sh test integration_test/tools_page_test.dart -d linux
```

## 界面语言

界面有中文和英文两种，设置“外观”里选，选了存到本机（安全存储的 `ui.language`），默认中文。主机发来的内容（员工的回复、报告、岗位名和员工名）不翻译。

代码里照旧写中文，外面包一层 `tr()`，英文写进 `lib/src/l10n/en.dart`，键就是中文原文：

```dart
Text(tr('新对话'))
Text(tr('有 {n} 条消息等你分派', {'n': count}))
```

- 带变量的写占位符 `{名字}`，不要用 `$变量` 拼进中文；中英两边占位符一样。
- 枚举、常量表里的中文（不能调 `tr()` 的地方）留中文原文，显示时过一遍 `tr()`，例子见 `InboxLight.label`。
- `test/l10n_test.dart` 查 `lib/` 下每句中文在 `en.dart` 里都有英文、没有用不到的英文、占位符一致，漏了 CI 会挂。确实不该翻译的（正则、写进文件的内容、认岗位名的关键词），在那一行末尾写 `// l10n: 不翻译`。
- 换语言时整棵界面树重建一遍，打开着的面板和输入不丢；已经生成的提示（比如一轮结束后的用量说明）保留生成时的语言。

## 主题皮肤（试做）

设置“外观”最下面能选主题皮肤：天穹（默认，原来的样子）、音符、小机器人、塔罗牌、动漫人物、古希腊神话。选的值存本机 `ui.skin`。代码在 `lib/src/ui/skin/`：

- `skin.dart`：皮肤列表、每套的浅色 / 深色 / 浮空玻璃窗配色（`shellFor`、`glassFor`，`tokens.dart` 的 `shellTheme`、`glassTheme` 按当前皮肤取）。
- `skin_art.dart`：背景和形象，全部用 Canvas 程序画，不用图片、字体图标或现成美术；形象是原创的，不照任何现有作品的角色。员工星球（`CelestialBody`）和小兵（`StoneCharm`）换成皮肤的形象，手势和排布不变。背景画一次就不动，不开定时器。
- 字体没换（内置字体会让安装包大 10–20MB）。轨道金线、星球名字的样式基本沿用天穹的。

只在 `flutter test` 的假主机里截图看过，真手机、真桌面没看过。

## 检查（和 CI 一致）

```sh
cd apps/flutter
dart format --output=none --set-exit-if-changed lib test tool integration_test
flutter analyze --fatal-infos
flutter test
dart run tool/check_licenses.dart
dart run tool/gen_protocol.dart --check
flutter build linux --release
```

CI 的 `flutter` 工作流在 PR 改到 `apps/flutter/` 或 `rust/web/src/types/` 时跑上面这些（只用 Linux）。安装包只在手动触发或打 `app-v*` 标签时打，都是 ToB 的 App：Linux（tar.gz）、Android（APK，配了发布密钥的 secrets 时用正式密钥签名，没配时是调试签名）、Windows（Inno Setup 安装程序，没有代码签名）；手动触发可选 `build=apk` 单独打 Android 安装包。打标签时这几个包挂到同名 Release，还没有就建草稿；手动触发时填 `release_tag`（比如 `app-v0.8.0`），可以补挂到一个已有的 Release，不会新建。签名公证的 macOS 包和 TestFlight 走 `app-release` 工作流，iOS 能不能编过看 `flutter-ios` 工作流。

### 打桌面版的包（App 和内核一起，G-8）

规格见 [`desktop.md`](../../docs/ip/desktop.md) 第 10 节。脚本在 `tool/package/`，每个系统要在那个系统上跑，先编好内核（`cargo build --release --locked -p ip-cli`）和 App（`tool/personal.sh build <系统> --release`）：

| 脚本 | 出什么 |
| --- | --- |
| `linux.sh <ip> <构建号> <输出目录>` | AppImage 和 `.deb`，架构随本机（x64、arm64） |
| `windows.ps1 -Kernel <ip.exe> -Build <构建号> -Out <输出目录>` | Inno Setup 安装程序，没有代码签名 |
| `macos.sh <arm64 的 ip> <x86_64 的 ip> <签名身份> <输出的 dmg>` | 两种架构合一的 `.dmg`；签名身份给 `-` 是临时签名 |
| `version.sh [新版本]` | 核对或一起改桌面版的 App 和内核的版本号 |
| `attach_release.sh <目录>` | 把包挂到 GitHub Release，只在发布的工作流里用 |

CI 的 `desktop-package` 工作流用它们出测试包，再跑 `test_deb.sh`、`test_windows.ps1`、`test_macos.sh` 装好、打开、查内核、卸载。装的时候旁边放着已经发布的 ToB 的 App，查两个互不影响。发布时打 `desktop-v*` 标签，`desktop-release` 工作流调用它，把 Windows、Linux 的包挂到 Release，再用同一个 `macos.sh` 打签名公证的 macOS 包。

依赖只用和 Apache-2.0 兼容的许可（BSD、MIT、Apache-2.0），`tool/check_licenses.dart` 按每个包的 LICENSE 正文查，认不出的就失败。现在的直接依赖：`flutter_secure_storage`、`flutter_markdown_plus`、`markdown`、`url_launcher`、`flutter_local_notifications`（都是 BSD-3-Clause），`tray_manager`、`window_manager`（MIT），扫码用的 `camera`、`zxing2`（BSD-3-Clause）和 `camera_macos`（MIT），拖文件用的 `desktop_drop`（Apache-2.0）。按包放行的例外只有 `dbus`（MPL-2.0，`flutter_local_notifications` 在 Linux 上用，原样使用）。Android 原生那边另有两个 Gradle 依赖：`com.google.firebase:firebase-messaging`（Apache-2.0，运行时要手机上闭源的谷歌 Play 服务）和 `androidx.core`（Apache-2.0）；只在测试时用的 `junit`（EPL-1.0）不进 App。

## 连真主机的端到端测试

在真的 App 里配对、看待办、开新对话发消息、等员工流式回复，再走一遍“路由拿不准 → 待办里选定岗位 → 员工接着回复”，最后忘掉主机。用系统真的安全存储和网络。

```sh
# 主机上（配了 auth_token_env，有一条路由规则，匹配不上的走决策卡）
ip device pair --config ip.yaml --name "测试设备"
# App 这边，2 分钟内
flutter test integration_test -d <设备> \
  --dart-define=IP_E2E_URL=https://ip.example.com \
  --dart-define=IP_E2E_CODE=<配对码>
```

最后还会打开星图，确认每位员工都在上面。可选：`IP_E2E_TEXT`（第一条消息，默认问 9 月 CPI，要能被路由规则分给某个员工）、`IP_E2E_UNROUTED`（一句路由规则匹配不上的话，给空字符串跳过决策卡那段）、`IP_E2E_SHOTS`（截屏目录，只在 Linux X11 上有用）。测完主机那边的设备记录还在，到控制台“设备”页吊销。

## 验证到哪一步

2026-11-21：

- `flutter test`：121 个测试，假主机。
- 真的 Linux 版 App（Xvfb 虚拟屏幕、GNOME 钥匙串）连本机真的 `ip serve`，**模型是假的**（一个本机的假 OpenAI 流式接口，回固定文字）：端到端测试在宽屏（1280 像素）和手机宽度（390 像素）各跑通一次；另外用 `xdotool` 在发布版里用真键盘配对、连发两条消息、Shift+Enter 换行。
- 手机排布（F-28）：2026-12-01，`flutter test` 全套（256 个）在假主机上跑过，其中手机宽度（390×844，带刘海和横条的安全区）查了排布、触屏拖星球换轨、面板抽屉、设置分页；真的 Linux 版（Xvfb，假主机、演示星球）在 390×844 的窗口里截图看过首页、面板、抽屉、员工面板和右栏、新建 Bot、设置。同日在实体 iPad Pro 12.9 英寸（第 4 代，iPadOS 27.2.1）检查了全屏横竖屏首页的状态栏间距、面板、设置和新建本地 Bot，并在 375 pt 窗口里验证了左栏抽屉、对话和底部员工详情。iPhone、Android 真机的手机排布和触屏手势仍待验证。
- 星图：同一台假模型的主机上配了一位协调员和十位员工，用脚本造了员工提问、协调员派活、任务过期、受阻、快到期、一轮失败、慢回复几种情况，在真的 Linux 版里看了位置、大小、理由和气泡，宽屏和手机宽度都点过。Impeller 的 GL 后端在这台机器的 Mesa 软件渲染上画 1 像素的圆描边会出方块、在透明度图层里画背景模糊会整块丢掉，已经绕开（轨道画成折线，气泡不做淡入动画）；真显卡上没试过。
- 待办和看报告（F-14）：同一台主机上把手写的报告放进员工工作目录，在真的 Linux 版（手机宽度）里从完成的任务结果打开报告、在报告里打开上一份、把受阻的任务改成已取消，主机上核对过状态。
- 任务页和岗位页（F-15）：真的 Linux 版（手机宽度）里用真键盘新建了任务（选负责人、选截止日期），主机上署了设备名、另开了执行对话；岗位页显示了主机算的当天费用和缓存命中，从岗位页点开和员工的新对话。
- 锁屏推送（F-21 之四）：`flutter test` 里 7 个测试用假的推送通道和假中转走登记、换令牌、开关、点通知；Kotlin 的解密用 RFC 8291 附录 A 的例子在 JVM 上核对过（`./gradlew :app:testDebugUnitTest`，4 个）。没用真的 Firebase 项目、没在真手机上收过推送。
- 锁屏推送（F-21 之五，iPhone）：2026-11-22，Swift 的解密测试（RFC 8291 附录 A 的例子，6 个）在 Linux 容器里用 Swift 6.0.3 和接口相同的 swift-crypto 跑过；`flutter test` 里用模拟的原生端测过方法通道 `ip/push` 的约定。CI 的 `flutter-ios` 工作流（macOS、Flutter 3.47.9）第一次跑（#50）：`flutter build ios --debug --no-codesign` 和 `--simulator` 都编过（App 带着通知扩展），8 个 Swift 测试（解密 6 个、通知改写 2 个）在 iPhone 模拟器上全过。没签名，没在真 iPhone、真 APNs 上收过推送；真机上怎么验在 `docs/ip/f21-iphone-handoff.md`。
- Android：2026-11-21 在容器里装了 Android SDK，`flutter build apk --debug` 编过（改锁屏推送之前和之后各一次），没在模拟器或真手机上跑过。iOS 只在 CI 上编过、在模拟器上跑过 Swift 单元测试，App 没在模拟器或真机上打开过；macOS、Windows 没编过也没跑过（容器里没有 Xcode）；CI 的安装包任务没触发过。真手机、真主机上的 HTTPS、Tailscale 都没试过。
