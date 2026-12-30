// 仅一次性 macOS 桌面的测试辅助程序。只截取指定客户端窗口。
import AppKit
import Vision

func require(_ ok: Bool, _ message: String) {
    if !ok {
        FileHandle.standardError.write(Data((message + "\n").utf8))
        exit(1)
    }
}
let args = CommandLine.arguments
let pid = pid_t(Int32(args[1])!)
guard let app = NSRunningApplication(processIdentifier: pid), app.bundleIdentifier == "online.openip.partner" else {
    fatalError("Partner is not running")
}
func front() {
    require(NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, "Partner is not frontmost")
}
func click(_ x: Double, _ y: Double) {
    front()
    let p = CGPoint(x:x, y:y)
    for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        let e = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: p, mouseButton: .left)!
        e.setIntegerValueField(.mouseEventClickState, value: 1)
        e.post(tap: .cghidEventTap)
        usleep(70000)
    }
}
switch args[2] {
case "click": click(Double(args[3])!, Double(args[4])!)
case "front": front()
case "scan":
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements], kCGNullWindowID) as! [[String: Any]]
    let windows = all.filter { ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 }
    let win = windows.compactMap { d -> (Int, CGRect)? in
        guard let id = d[kCGWindowNumber as String] as? Int,
              let b = d[kCGWindowBounds as String],
              let rect = CGRect(dictionaryRepresentation: b as! CFDictionary), rect.width > 450 else {return nil}
        return (id,rect)
    }.max { $0.1.width * $0.1.height < $1.1.width * $1.1.height }
    require(win != nil,"No visible Partner window")
    let (id,bounds) = win!
    let task=Process()
    task.executableURL=URL(fileURLWithPath:"/usr/sbin/screencapture")
    task.arguments=["-x","-o","-l",String(id),args[3]]
    try task.run()
    task.waitUntilExit()
    require(task.terminationStatus == 0, "Window capture unavailable")
    let request=VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.recognitionLanguages=["zh-Hans","en-US"]
    request.usesLanguageCorrection=false
    try VNImageRequestHandler(url:URL(fileURLWithPath:args[3]), options: [:]).perform([request])
    var rows = [[String:Any]]()
    for o in request.results ?? [] {
        guard let s=o.topCandidates(1).first?.string else { continue }
        let b=o.boundingBox
        rows.append(["text":s,"x":bounds.minX+b.midX*bounds.width,"y":bounds.minY+(1-b.midY)*bounds.height,"w":b.width*bounds.width,"h":b.height*bounds.height])
    }
    let data: [String:Any] = ["x":bounds.minX,"y":bounds.minY,"w":bounds.width,"h":bounds.height,"rows":rows]
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: data))
default: fatalError("unknown operation")
}
