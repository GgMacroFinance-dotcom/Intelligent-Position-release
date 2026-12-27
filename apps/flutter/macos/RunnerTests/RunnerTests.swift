import Cocoa
import XCTest
@testable import intelligent_position

class RunnerTests: XCTestCase {

  @MainActor
  func testFirstLaunchFitsVisibleScreen() throws {
    let window = makeWindow()
    let visible = try XCTUnwrap(window.screen ?? NSScreen.main).visibleFrame
    let name = UUID().uuidString
    defer { NSWindow.removeFrame(usingName: name) }

    window.restoreMainFrame(named: name)
    let preferred = window.frameRect(forContentRect: NSRect(x: 0, y: 0, width: 1120, height: 760))
    XCTAssertEqual(window.frame.width, min(preferred.width, visible.width), accuracy: 1)
    XCTAssertEqual(window.frame.height, min(preferred.height, visible.height), accuracy: 1)
    XCTAssertEqual(window.frame.midX, visible.midX, accuracy: 1)
    XCTAssertEqual(window.frame.midY, visible.midY, accuracy: 1)
    XCTAssertEqual(window.frameAutosaveName, name)
  }

  @MainActor
  func testRestoresSavedSizeAndPosition() throws {
    let first = makeWindow()
    let visible = try XCTUnwrap(first.screen ?? NSScreen.main).visibleFrame
    let saved = visible.insetBy(dx: 64, dy: 80).integral
    let name = UUID().uuidString
    defer { NSWindow.removeFrame(usingName: name) }
    first.setFrame(saved, display: false)
    first.saveFrame(usingName: name)

    let next = makeWindow()
    next.restoreMainFrame(named: name)
    XCTAssertEqual(next.frame, first.frame)
  }

  /// 去掉 App Sandbox 前的窗口位置搬得过来，只搬一次，不覆盖新的（docs/ip/desktop.md 4.4）。
  func testMigratesWindowFrameFromOldContainer() throws {
    let key = SandboxMigration.keys[0]
    let plist = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).plist")
    defer { try? FileManager.default.removeItem(at: plist) }
    let old: NSDictionary = [key: "10 20 900 700 0 0 1920 1080 ", "别的": "不搬"]
    try old.write(to: plist)

    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    SandboxMigration.migrate(from: plist, to: defaults)
    XCTAssertEqual(defaults.string(forKey: key), "10 20 900 700 0 0 1920 1080 ")
    XCTAssertNil(defaults.object(forKey: "别的"))

    // 之后用户挪过窗口，再打开不能被旧的盖回去。
    defaults.set("新的", forKey: key)
    SandboxMigration.migrate(from: plist, to: defaults)
    XCTAssertEqual(defaults.string(forKey: key), "新的")
  }

  /// App 拉起的子进程能不能再用 `sandbox-exec` 隔离命令：App 自己在 App Sandbox 里时不行。
  /// CI 另外拿旧权限跑一遍这一条，确认它在旧权限下会失败，不是怎么跑都过。
  func testChildProcessCanUseSandboxExec() throws {
    let (code, output) = try run("/usr/bin/sandbox-exec", ["-p", "(version 1)(allow default)", "/usr/bin/true"])
    XCTAssertEqual(code, 0, output)
  }

  /// 从 App 里拉起内核的沙箱测试（`ip-tools` 的 `seatbelt_confines_shell`，用的是内核真的规则）：
  /// 读不到别的员工的文件，写不出工作目录，不能联网。`IP_SEATBELT_TEST` 是编好的测试程序，CI 里给。
  func testKernelSandboxConfinesCommands() throws {
    guard let binary = ProcessInfo.processInfo.environment["IP_SEATBELT_TEST"] else {
      throw XCTSkip("没给 IP_SEATBELT_TEST")
    }
    let (code, output) = try run(binary, ["tests::seatbelt_confines_shell", "--exact", "--nocapture"])
    print(output)
    XCTAssertEqual(code, 0, output)
    XCTAssertTrue(output.contains("1 passed"), output)
  }

  /// 环境变量只给最基本的：测试时 App 自己带着 XCTest 的注入变量，不能传给子进程。
  private func run(_ path: String, _ arguments: [String]) throws -> (Int32, String) {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: path)
    process.arguments = arguments
    process.environment = [
      "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": NSHomeDirectory(),
      "TMPDIR": NSTemporaryDirectory(), "IP_REQUIRE_SEATBELT": "1",
    ]
    let pipe = Pipe()
    process.standardOutput = pipe
    process.standardError = pipe
    try process.run()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    return (process.terminationStatus, String(decoding: data, as: UTF8.self))
  }

  @MainActor
  private func makeWindow() -> MainFlutterWindow {
    MainFlutterWindow(
      contentRect: NSRect(x: 100, y: 100, width: 800, height: 600),
      styleMask: [.titled, .closable, .miniaturizable, .resizable],
      backing: .buffered, defer: false)
  }

}
