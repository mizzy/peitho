// Inspect only on-screen windows owned by the fresh PowerPoint process.
// No Accessibility or AppleScript automation is used.
import AppKit
import CoreGraphics
import Darwin
import Foundation

let bundleIdentifier = "com.microsoft.Powerpoint"

enum FileState: String {
    case opened, repair, timeout, unreadable, skipped
}

struct StableWindowState {
    private var observed: FileState?
    private var stableSince: TimeInterval = 0

    mutating func observe(_ current: FileState?, at now: TimeInterval) -> FileState? {
        if current != observed {
            observed = current
            stableSince = now
        }
        guard let current else { return nil }
        let requiredDuration: TimeInterval = current == .opened ? 3 : 1
        return now - stableSince >= requiredDuration ? current : nil
    }
}

func diagnostic(_ text: String) {
    FileHandle.standardError.write(Data((text + "\n").utf8))
}

func tick() {
    RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
}

func powerpointIsRunning() -> Bool {
    !NSRunningApplication.runningApplications(withBundleIdentifier: bundleIdentifier).isEmpty
}

// A new instance gives the completion handler the PID this invocation owns,
// even if someone launches their own PowerPoint after the preflight check.
final class LaunchResult {
    private let lock = NSLock()
    private var value: (NSRunningApplication?, Error?)?

    func set(_ application: NSRunningApplication?, _ error: Error?) {
        lock.lock()
        defer { lock.unlock() }
        value = (application, error)
    }

    func get() -> (NSRunningApplication?, Error?)? {
        lock.lock()
        defer { lock.unlock() }
        return value
    }
}

func windowState(pid: pid_t, file: URL) -> FileState? {
    guard let windows = CGWindowListCopyWindowInfo(
        [.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID
    ) as? [[String: Any]] else { return nil }
    let names = windows.filter {
        ($0[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value == pid
            && ($0[kCGWindowLayer as String] as? NSNumber)?.intValue == 0
    }.map { $0[kCGWindowName as String] as? String ?? "" }
    // A repair dialog can coexist with the document window: repair wins.
    if names.contains("") { return .repair }
    let fileNames = [file.lastPathComponent, file.deletingPathExtension().lastPathComponent]
    if names.contains(where: { name in
        fileNames.contains(where: { name == $0 || name.hasPrefix($0 + " — ") })
    }) { return .opened }
    return nil
}

// Quit only the instance returned by our launch, including after repair. A
// modal dialog may refuse a normal quit, so bound each grace period by PID.
@discardableResult
func quit(_ application: NSRunningApplication, pid: pid_t) -> Bool {
    guard pid > 0 else {
        diagnostic("Refusing to stop PowerPoint with non-positive PID \(pid).")
        return false
    }
    application.terminate()
    for nextSignal in [SIGTERM, SIGKILL] {
        let deadline = ProcessInfo.processInfo.systemUptime + 2
        while !application.isTerminated && ProcessInfo.processInfo.systemUptime < deadline {
            tick()
        }
        if application.isTerminated { return true }
        kill(pid, nextSignal)
    }
    let deadline = ProcessInfo.processInfo.systemUptime + 2
    while !application.isTerminated && ProcessInfo.processInfo.systemUptime < deadline {
        tick()
    }
    return application.isTerminated
}

func check(_ file: URL, applicationURL: URL, timeout: TimeInterval) -> (FileState, Bool) {
    let deadline = ProcessInfo.processInfo.systemUptime + timeout
    let result = LaunchResult()
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.createsNewApplicationInstance = true
    configuration.addsToRecentItems = false
    NSWorkspace.shared.open([file], withApplicationAt: applicationURL, configuration: configuration) {
        result.set($0, $1)
    }
    while result.get() == nil && ProcessInfo.processInfo.systemUptime < deadline { tick() }
    let launch = result.get()
    guard let (application, error) = launch, let application else {
        if let launch {
            diagnostic("PowerPoint launch failed for \(file.path): \(launch.1?.localizedDescription ?? "no application returned")")
        } else {
            diagnostic("PowerPoint launch timed out for \(file.path). A PowerPoint instance may still be running.")
        }
        return (.timeout, false)
    }
    if let error { diagnostic("PowerPoint launch reported: \(error.localizedDescription)") }
    let pid = application.processIdentifier
    guard pid > 0 else {
        diagnostic("Invalid PowerPoint PID \(pid) for \(file.path); refusing to inspect or stop it.")
        return (.timeout, false)
    }
    if ProcessInfo.processInfo.systemUptime >= deadline {
        if error == nil {
            diagnostic("PowerPoint launch timed out for \(file.path). A PowerPoint instance may still be running.")
        }
        return (.timeout, quit(application, pid: pid))
    }
    var state = FileState.timeout
    var observation = StableWindowState()
    while !application.isTerminated && ProcessInfo.processInfo.systemUptime < deadline {
        let current = windowState(pid: pid, file: file)
        let now = ProcessInfo.processInfo.systemUptime
        // Let transient startup windows settle, and recheck opened windows for
        // three seconds so late repair dialogs are observed (repair needs one).
        if let stable = observation.observe(current, at: now) {
            state = stable
            break
        }
        tick()
    }
    let stopped = quit(application, pid: pid)
    if !stopped { diagnostic("Could not stop PowerPoint PID \(pid); refusing further launches.") }
    return (state, stopped)
}

let arguments = Array(CommandLine.arguments.dropFirst())
guard !arguments.isEmpty else {
    diagnostic("Usage: pptx-powerpoint-check file.pptx [file.pptx ...]")
    exit(2)
}
guard CGPreflightScreenCaptureAccess() else {
    diagnostic("Screen Recording permission is required for the terminal app running this check. Enable it in System Settings > Privacy & Security > Screen Recording, then restart the terminal app.")
    exit(2)
}
guard !powerpointIsRunning() else {
    diagnostic("Refusing to start: PowerPoint is already running. Quit it before running this check.")
    exit(2)
}
let timeoutText = ProcessInfo.processInfo.environment["PPTX_POWERPOINT_TIMEOUT"] ?? "20"
guard let timeout = TimeInterval(timeoutText), timeout.isFinite, timeout > 0 else {
    diagnostic("PPTX_POWERPOINT_TIMEOUT must be a positive number of seconds.")
    exit(2)
}
guard let applicationURL = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleIdentifier) else {
    diagnostic("Microsoft PowerPoint is not installed.")
    exit(2)
}

var succeeded = true
var canLaunch = true
for path in arguments {
    let file = URL(fileURLWithPath: path).standardizedFileURL
    var state = FileState.skipped
    if canLaunch && powerpointIsRunning() {
        diagnostic("PowerPoint started outside this check; refusing to touch that session.")
        canLaunch = false
    }
    if canLaunch {
        if !FileManager.default.isReadableFile(atPath: file.path) {
            state = .unreadable
            diagnostic("Cannot read \(path)")
        } else {
            let result = check(file, applicationURL: applicationURL, timeout: timeout)
            state = result.0
            canLaunch = result.1
        }
    }
    print("\(path): \(state.rawValue)")
    if state != .opened || !canLaunch { succeeded = false }
}
exit(succeeded ? 0 : 1)
