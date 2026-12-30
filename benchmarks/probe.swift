// Measures an app from the outside, the same way for every framework.
//   probe access                      is this terminal allowed to capture windows?
//   probe start <seconds> <exe> …     starts the app; prints when its window and its content appear
//   probe spawn <exe> …              starts the app and prints its process id
//   probe close <pid>                 clicks the close button of the app's window
//   probe reopen <seconds> <pid>      sends what a click on the Dock icon sends; prints as "start" does
//   probe shot <pid> <file.png>      saves a picture of the app's window, and of nothing else
//   probe film <pid> <seconds> <file.mov>   records the app's window, and nothing else
//   probe family <pid>                the app's processes, with the web view helpers it is responsible for
import AppKit
import ScreenCaptureKit

typealias Responsible = @convention(c) (pid_t) -> pid_t
let responsible = unsafeBitCast(dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_get_pid_responsible_for_pid"), to: Responsible?.self)

/// Starts a program the way Finder does: responsible for itself. Otherwise macOS counts its web view
/// helpers as the terminal's, and they are missing from the app's memory.
func spawn(_ command: [String]) -> pid_t {
    typealias Disclaim = @convention(c) (UnsafeMutablePointer<posix_spawnattr_t?>, Int32) -> Int32
    let disclaim = unsafeBitCast(dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_spawnattrs_setdisclaim"), to: Disclaim.self)
    var attributes: posix_spawnattr_t?, files: posix_spawn_file_actions_t?, pid: pid_t = 0
    posix_spawnattr_init(&attributes)
    guard disclaim(&attributes, 1) == 0 else { fatalError("can't disclaim responsibility") }
    posix_spawn_file_actions_init(&files)
    for output in [Int32(1), 2] { posix_spawn_file_actions_addopen(&files, output, "/dev/null", O_WRONLY, 0) }
    var words = command.map { strdup($0) } + [nil]
    guard posix_spawn(&pid, command[0], &files, &attributes, &words, environ) == 0 else { fatalError("can't start \(command[0])") }
    return pid
}

func now() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1e6 }

func parent(_ pid: pid_t) -> pid_t {
    var info = proc_bsdinfo()
    let size = Int32(MemoryLayout<proc_bsdinfo>.size)
    return proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size ? pid_t(info.pbi_ppid) : -1
}

func family(_ root: pid_t) -> [pid_t] {
    var all = [pid_t](repeating: 0, count: 8192)
    let count = proc_listallpids(&all, Int32(all.count * MemoryLayout<pid_t>.size))
    return all.prefix(Int(count)).filter { pid in
        pid > 0 && (pid == root || parent(pid) == root || (pid != root && responsible?(pid) == root))
    }
}

func name(_ pid: pid_t) -> String {
    var buffer = [CChar](repeating: 0, count: 4096)
    proc_pidpath(pid, &buffer, UInt32(buffer.count))
    return URL(fileURLWithPath: String(cString: buffer)).lastPathComponent
}

/// The app's normal window, if it is on the screen.
func window(_ pid: pid_t) -> CGWindowID? {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return list.first {
        $0[kCGWindowOwnerPID as String] as? pid_t == pid && $0[kCGWindowLayer as String] as? Int == 0
            && ($0[kCGWindowAlpha as String] as? Double ?? 0) > 0
    }?[kCGWindowNumber as String] as? CGWindowID
}

/// How many different colours the middle of the window has: 1 or 2 while it is blank.
func colours(_ image: CGImage) -> Int {
    let (w, h) = (190, 160)
    var pixels = [UInt32](repeating: 0, count: w * h)
    let context = CGContext(data: &pixels, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .none
    context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    // Without the title bar, which every app has at once.
    return Set(pixels[(w * 16)...].map { $0 & 0x00F0F0F0 }).count
}

/// Clicks the close button, as a person would. Needs permission for accessibility.
func closeWindow(_ pid: pid_t) {
    func value(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
        var found: CFTypeRef?
        return AXUIElementCopyAttributeValue(element, key as CFString, &found) == .success ? found : nil
    }
    guard let shown = (value(AXUIElementCreateApplication(pid), kAXWindowsAttribute) as? [AXUIElement])?.first,
          let button = value(shown, kAXCloseButtonAttribute),
          AXUIElementPerformAction(button as! AXUIElement, kAXPressAction as CFString) == .success
    else { print("can't close the window"); exit(1) }
    let start = now()
    while window(pid) != nil {
        if now() - start > 5000 { print("the window stays open"); exit(1) }
        usleep(5000)
    }
}

/// Addressed to one process, so another copy of the app is left alone.
func reopen(_ pid: pid_t) throws {
    let event = NSAppleEventDescriptor(eventClass: AEEventClass(kCoreEventClass), eventID: AEEventID(kAEReopenApplication),
                                       targetDescriptor: NSAppleEventDescriptor(processIdentifier: pid),
                                       returnID: AEReturnID(kAutoGenerateReturnID), transactionID: AETransactionID(kAnyTransactionID))
    _ = try event.sendEvent(options: .noReply, timeout: 5)
}

func measure(_ limit: Double, _ open: () throws -> pid_t) async throws {
    let start = now()
    let pid = try open()
    var shown: Double?, drawn: Double?, id: CGWindowID?
    while now() - start < limit * 1000, id == nil {
        id = window(pid)
        if id != nil { shown = now() - start } else { usleep(2000) }
    }
    if let id, CGPreflightScreenCaptureAccess() {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        if let target = content.windows.first(where: { $0.windowID == id }) {
            let options = SCStreamConfiguration()
            options.width = 760; options.height = 640; options.showsCursor = false
            let filter = SCContentFilter(desktopIndependentWindow: target)
            while now() - start < limit * 1000, drawn == nil {
                let taken = now()
                let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: options)
                if colours(image) > 6 { drawn = taken - start }
            }
        }
    }
    let result: [String: Any] = ["pid": pid, "window_ms": shown ?? NSNull(), "content_ms": drawn ?? NSNull()]
    print(String(data: try JSONSerialization.data(withJSONObject: result), encoding: .utf8)!)
}

func shot(_ pid: pid_t, _ file: String) async throws {
    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
    guard let id = window(pid), let target = content.windows.first(where: { $0.windowID == id }) else { print("no window"); exit(1) }
    let filter = SCContentFilter(desktopIndependentWindow: target)
    let options = SCStreamConfiguration()
    options.width = Int(target.frame.width * 2); options.height = Int(target.frame.height * 2); options.showsCursor = false
    let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: options)
    try NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: file))
}

final class Finished: NSObject, SCRecordingOutputDelegate {
    var done = false
    func recordingOutputDidFinishRecording(_ output: SCRecordingOutput) { done = true }
    func recordingOutput(_ output: SCRecordingOutput, didFailWithError error: Error) { print(error); exit(1) }
}

func film(_ pid: pid_t, _ seconds: Double, _ file: String) async throws {
    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
    guard let id = window(pid), let target = content.windows.first(where: { $0.windowID == id }) else { print("no window"); exit(1) }
    let filter = SCContentFilter(desktopIndependentWindow: target)
    let options = SCStreamConfiguration()
    let scale = Double(filter.pointPixelScale)
    options.width = Int(target.frame.width * scale); options.height = Int(target.frame.height * scale)
    options.showsCursor = false; options.minimumFrameInterval = CMTime(value: 1, timescale: 60)
    let recording = SCRecordingOutputConfiguration()
    recording.outputURL = URL(fileURLWithPath: file); recording.outputFileType = .mov; recording.videoCodecType = .h264
    let finished = Finished()
    let stream = SCStream(filter: filter, configuration: options, delegate: nil)
    try stream.addRecordingOutput(SCRecordingOutput(configuration: recording, delegate: finished))
    try await stream.startCapture()
    try await Task.sleep(for: .seconds(seconds))
    try await stream.stopCapture()
    for _ in 0..<50 where !finished.done { try await Task.sleep(for: .milliseconds(100)) }
    print("scale", scale, "size", options.width, options.height)
}

_ = NSApplication.shared
let arguments = CommandLine.arguments
switch arguments.dropFirst().first {
case "access": print(CGPreflightScreenCaptureAccess())
case "start": try await measure(Double(arguments[2])!) { spawn(Array(arguments.dropFirst(3))) }
case "close": closeWindow(pid_t(arguments[2])!)
case "reopen":
    let pid = pid_t(arguments[3])!
    guard window(pid) == nil else { print("the window is already open"); exit(1) }
    try await measure(Double(arguments[2])!) { try reopen(pid); return pid }
case "spawn": print(spawn(Array(arguments.dropFirst(2))))
case "shot": try await shot(pid_t(arguments[2])!, arguments[3])
case "film": try await film(pid_t(arguments[2])!, Double(arguments[3])!, arguments[4])
case "family": for pid in family(pid_t(arguments[2])!) { print(pid, name(pid)) }
default: print("usage: probe access | start <seconds> <exe> … | family <pid>"); exit(2)
}
