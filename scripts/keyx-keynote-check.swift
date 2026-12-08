// Development-machine inspection, not a visual acceptance assertion.
// Usage: open FILE OUTDIR | compare FILE DECK OUTDIR (OUTDIR new or empty).
// Status: 0 no warnings; 2 usage/environment; 3 warnings; 4 manual inspection;
// 1 other failure. Signals return 128 + signal after closing only our copy.
// Every Keynote operation has a 60-second deadline. Never save or quit Keynote.
import AppKit
import ApplicationServices
import Darwin
import Foundation
import ImageIO
import PDFKit
import UniformTypeIdentifiers

let keynoteBundleID = "com.apple.Keynote"
let operationTimeout: TimeInterval = 60
var receivedSignal: Int32 = 0

struct CheckError: Error, CustomStringConvertible {
    let description: String
    var status: Int32 = 1
}

func diagnostic(_ message: String) {
    FileHandle.standardError.write(Data((message + "\n").utf8))
}

func inactiveKeynoteSuffix(_ application: NSRunningApplication?) -> String {
    application?.isActive == false ? " (Keynote was not the active application)" : ""
}

func checkSignal(ignoringSignals: Bool = false) throws {
    if !ignoringSignals && receivedSignal != 0 {
        throw CheckError(description: "Interrupted by signal \(receivedSignal).", status: 128 + receivedSignal)
    }
}

func tick() { RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.05)) }

struct Deadline {
    let end: TimeInterval
    let seconds: TimeInterval
    let label: String
    let ignoringSignals: Bool

    init(_ label: String, seconds: TimeInterval = operationTimeout, ignoringSignals: Bool = false) {
        self.label = label
        self.seconds = seconds
        end = ProcessInfo.processInfo.systemUptime + seconds
        self.ignoringSignals = ignoringSignals
    }

    var remaining: TimeInterval { end - ProcessInfo.processInfo.systemUptime }

    func check() throws {
        try checkSignal(ignoringSignals: ignoringSignals)
        if remaining <= 0 {
            throw CheckError(description: "\(label) timed out (\(String(format: "%g", seconds))-second operation limit).")
        }
    }
}

final class Pending<Value> {
    private let lock = NSLock()
    private var result: Result<Value, Error>?

    func finish(_ value: Value?, _ error: Error?) {
        lock.lock()
        defer { lock.unlock() }
        if let error { result = .failure(error) }
        else if let value { result = .success(value) }
        else { result = .failure(CheckError(description: "Operation returned no result.")) }
    }

    func wait(_ deadline: Deadline) throws -> Value {
        while true {
            try deadline.check()
            lock.lock()
            let current = result
            lock.unlock()
            if let current { return try current.get() }
            tick()
        }
    }
}

func appleString(_ value: String) -> String {
    "\"" + value.replacingOccurrences(of: "\\", with: "\\\\")
        .replacingOccurrences(of: "\"", with: "\\\"")
        .replacingOccurrences(of: "\r", with: "\\r")
        .replacingOccurrences(of: "\n", with: "\\n") + "\""
}

func write(_ text: String, to url: URL) throws {
    try Data(text.utf8).write(to: url, options: .atomic)
}

// Child processes are osascript, screencapture or the selected Peitho binary.
// A blocked osascript can be stopped without terminating the Keynote process.
func runProcess(_ executable: URL, _ arguments: [String], directory: URL,
                deadline: Deadline) throws -> String {
    let output = directory.appendingPathComponent(UUID().uuidString + ".stdout")
    let errors = directory.appendingPathComponent(UUID().uuidString + ".stderr")
    FileManager.default.createFile(atPath: output.path, contents: nil)
    FileManager.default.createFile(atPath: errors.path, contents: nil)
    let stdout = try FileHandle(forWritingTo: output)
    let stderr = try FileHandle(forWritingTo: errors)
    defer {
        try? stdout.close()
        try? stderr.close()
        try? FileManager.default.removeItem(at: output)
        try? FileManager.default.removeItem(at: errors)
    }
    let process = Process()
    process.executableURL = executable
    process.arguments = arguments
    process.standardOutput = stdout
    process.standardError = stderr
    try deadline.check()
    try process.run()
    do {
        while process.isRunning { try deadline.check(); tick() }
    } catch {
        process.terminate()
        let grace = ProcessInfo.processInfo.systemUptime + 1
        while process.isRunning && ProcessInfo.processInfo.systemUptime < grace { tick() }
        if process.isRunning && process.processIdentifier > 0 { kill(process.processIdentifier, SIGKILL) }
        throw error
    }
    let result = try String(contentsOf: output, encoding: .utf8)
    let errorText = try String(contentsOf: errors, encoding: .utf8)
    guard process.terminationStatus == 0 else {
        throw CheckError(description: "\(deadline.label) failed (status \(process.terminationStatus)): \(errorText)")
    }
    if !errorText.isEmpty { diagnostic(errorText.trimmingCharacters(in: .whitespacesAndNewlines)) }
    return result
}

func keynote16() throws -> (URL, String) {
    var candidates: [URL] = []
    if let resolved = NSWorkspace.shared.urlForApplication(withBundleIdentifier: keynoteBundleID) {
        candidates.append(resolved)
    }
    candidates += NSWorkspace.shared.urlsForApplications(withBundleIdentifier: keynoteBundleID)
    var inspected: [String] = []
    for url in candidates {
        guard let bundle = Bundle(url: url), bundle.bundleIdentifier == keynoteBundleID else { continue }
        let version = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "unknown"
        inspected.append("\(url.path) (\(version))")
        if version.split(separator: ".").first == "16" { return (url.resolvingSymlinksInPath(), version) }
    }
    throw CheckError(description: "Keynote 16 with bundle ID \(keynoteBundleID) is required. Installed candidates: \(inspected.joined(separator: ", "))", status: 2)
}

// Japanese titles were measured on 2026-12-08. English MENU titles are
// unmeasured conveniences; English panel content is deliberately unclassified.
let warningsMenuTitles = [(show: "警告を表示", hide: "警告を非表示"),
                         (show: "Show Warnings", hide: "Hide Warnings")]
let noWarningsText = "このプレゼンテーションの警告はありません。"
let warningIntroduction = ["このプレゼンテーションは外観が変わることがあります。",
                           "Keynoteで開いたときに変更された内容のリストです。"]

func isWarningsTitle(_ title: String) -> Bool {
    ["警告", "Warnings"].contains { title == $0 || title.hasPrefix($0 + " - ") }
}

func warningsMenuShown(_ title: String) -> Bool? {
    for titles in warningsMenuTitles {
        if title == titles.show { return false }
        if title == titles.hide { return true }
    }
    return nil
}

func classifyWarnings(_ lines: [String]) -> Int32 {
    // Shape alone is insufficient: confirm it with MEASURED text.
    // English content was not measured and always requires a human.
    if lines == [noWarningsText] { return 0 }
    if lines.count >= 3 && Array(lines.prefix(2)) == warningIntroduction { return 3 }
    return 4
}

final class Accessibility {
    let application: AXUIElement
    let deadline: Deadline

    init(pid: pid_t, deadline: Deadline) {
        application = AXUIElementCreateApplication(pid)
        self.deadline = deadline
    }

    func prepareRequest() throws {
        try deadline.check()
        AXUIElementSetMessagingTimeout(application, Float(min(2, deadline.remaining)))
    }

    func value(_ element: AXUIElement, _ attribute: String) throws -> CFTypeRef? {
        try prepareRequest()
        var value: CFTypeRef?
        let error = AXUIElementCopyAttributeValue(element, attribute as CFString, &value)
        if error == .noValue || error == .attributeUnsupported { return nil }
        guard error == .success else {
            throw CheckError(description: "Accessibility \(attribute): \(error.rawValue)")
        }
        return value
    }

    func string(_ element: AXUIElement, _ attribute: String) throws -> String? {
        try value(element, attribute) as? String
    }

    func elements(_ element: AXUIElement, _ attribute: String) throws -> [AXUIElement] {
        try value(element, attribute) as? [AXUIElement] ?? []
    }

    func windows() throws -> [AXUIElement] { try elements(application, kAXWindowsAttribute) }

    func mainWindow() throws -> AXUIElement? {
        guard let window = try value(application, kAXMainWindowAttribute) else { return nil }
        guard CFGetTypeID(window) == AXUIElementGetTypeID() else {
            throw CheckError(description: "Accessibility returned an invalid main window.")
        }
        return (window as! AXUIElement)
    }

    func raiseWindow(_ window: AXUIElement) throws {
        try prepareRequest()
        let main = AXUIElementSetAttributeValue(window, kAXMainAttribute as CFString, kCFBooleanTrue)
        guard main == .success else {
            throw CheckError(description: "Cannot make the document window main: Accessibility AXMain: \(main.rawValue)")
        }
        try prepareRequest()
        let raised = AXUIElementPerformAction(window, kAXRaiseAction as CFString)
        guard raised == .success else {
            throw CheckError(description: "Cannot raise the document window: Accessibility AXRaise: \(raised.rawValue)")
        }
    }

    func press(_ element: AXUIElement, label: String) throws {
        try prepareRequest()
        let result = AXUIElementPerformAction(element, kAXPressAction as CFString)
        guard result == .success else { throw CheckError(description: "\(label): Accessibility AXPress: \(result.rawValue)") }
    }

    func panels(stem: String? = nil) throws -> [AXUIElement] {
        try windows().filter { window in
            guard try string(window, kAXSubroleAttribute) == kAXFloatingWindowSubrole else { return false }
            let title = try string(window, kAXTitleAttribute) ?? ""
            guard isWarningsTitle(title) else { return false }
            return stem.map { title.contains($0) } ?? true
        }
    }

    // Iterative preorder preserves the measured order of AXStaticText values.
    func descendants(_ root: AXUIElement) throws -> [AXUIElement] {
        var pending = [root]
        var found: [AXUIElement] = []
        while let item = pending.popLast() {
            try deadline.check()
            guard found.count < 10000 else { throw CheckError(description: "Accessibility tree is unexpectedly large.") }
            found.append(item)
            pending += try elements(item, kAXChildrenAttribute).reversed()
        }
        return found
    }

    func enabledWarningsItem() throws -> (element: AXUIElement, shown: Bool)? {
        guard let bar = try value(application, kAXMenuBarAttribute) else { return nil }
        let menuBar = bar as! AXUIElement
        var matches: [(element: AXUIElement, shown: Bool)] = []
        var pending = try elements(menuBar, kAXChildrenAttribute)
        var visited = 0
        // Inspect every menu, skip missing separator titles, and never use a
        // disabled item to infer visibility or request a change.
        while let item = pending.popLast() {
            try deadline.check()
            visited += 1
            guard visited <= 10000 else { throw CheckError(description: "Accessibility menu tree is unexpectedly large.") }
            if (try? string(item, kAXRoleAttribute)) == kAXMenuItemRole,
               let title = try? string(item, kAXTitleAttribute), let shown = warningsMenuShown(title),
               (try? value(item, kAXEnabledAttribute)) as? Bool == true {
                matches.append((item, shown))
            }
            pending += (try? elements(item, kAXChildrenAttribute)) ?? []
        }
        guard matches.count <= 1 else { throw CheckError(description: "The enabled Warnings menu item is ambiguous.") }
        return matches.first
    }

    func initialWarningsVisibility(keynote: NSRunningApplication) throws -> Bool {
        if let item = try enabledWarningsItem() { return item.shown }
        guard keynote.isActive else {
            throw CheckError(description: "cannot verify Warnings panel visibility while Keynote is inactive")
        }
        return try !panels().isEmpty
    }

    func setLogicalWarningsVisibility(_ shown: Bool) throws {
        var requested = false
        while true {
            try deadline.check()
            guard let item = try enabledWarningsItem() else {
                throw CheckError(description: "No enabled Warnings menu item found.")
            }
            // Re-read before both pressing and accepting the result: import
            // can change the title during the rest of the menu-tree walk.
            guard let title = try string(item.element, kAXTitleAttribute),
                  let current = warningsMenuShown(title),
                  (try value(item.element, kAXEnabledAttribute)) as? Bool == true else {
                throw CheckError(description: "The Warnings menu item changed or became disabled.")
            }
            if current == shown { return }
            if !requested {
                try press(item.element, label: "Cannot toggle Warnings panel")
                requested = true
            }
            tick()
        }
    }

    func hideWarnings() throws {
        for panel in try panels() {
            guard let value = try value(panel, kAXCloseButtonAttribute),
                  CFGetTypeID(value) == AXUIElementGetTypeID() else {
                throw CheckError(description: "Warnings panel AXCloseButton is unavailable.")
            }
            let button = value as! AXUIElement
            try press(button, label: "Cannot close Warnings panel")
        }
        // This also works for the bare panel left behind with no documents.
        while try !panels().isEmpty { try deadline.check(); tick() }
    }

    func followScratchPanel(stem: String, window: AXUIElement, keynote: NSRunningApplication) throws {
        var seenTitle = "<none>"
        var nextRaise = ProcessInfo.processInfo.systemUptime + 2
        do {
            try setLogicalWarningsVisibility(true)
            let refreshAt = ProcessInfo.processInfo.systemUptime + 3
            var refreshed = false
            while true {
                try deadline.check()
                let current = try panels()
                let titles = try current.compactMap { try string($0, kAXTitleAttribute) }
                if !titles.isEmpty { seenTitle = titles.joined(separator: ", ") }
                if titles.filter({ $0.contains(stem) }).count == 1 { return }
                if !refreshed && ProcessInfo.processInfo.systemUptime >= refreshAt {
                    // Logical "shown" can outlive an AppKit-hidden/stale
                    // floating window. Force one fresh, enabled hide/show cycle.
                    try setLogicalWarningsVisibility(false)
                    try setLogicalWarningsVisibility(true)
                    refreshed = true
                    nextRaise = ProcessInfo.processInfo.systemUptime + 2
                }
                // Allow the measured 1.5-second retitle to finish between raises.
                if !current.isEmpty && ProcessInfo.processInfo.systemUptime >= nextRaise {
                    try raiseWindow(window)
                    nextRaise = ProcessInfo.processInfo.systemUptime + 2
                }
                tick()
            }
        } catch {
            try checkSignal(ignoringSignals: deadline.ignoringSignals)
            let reason = deadline.remaining <= 0 ? "Warnings panel did not follow the scratch document" : String(describing: error)
            throw CheckError(description: "\(reason); observed Warnings panel title: \(seenTitle)" + inactiveKeynoteSuffix(keynote))
        }
    }

    func content(_ panel: AXUIElement) throws -> [String] {
        guard let title = try string(panel, kAXTitleAttribute) else {
            throw CheckError(description: "Warnings panel title unreadable.")
        }
        var lines: [String] = []
        for item in try descendants(panel) where try string(item, kAXRoleAttribute) == kAXStaticTextRole {
            guard let text = try string(item, kAXValueAttribute) else {
                throw CheckError(description: "Warnings panel static text unreadable.")
            }
            if text == title { continue }
            lines += text.components(separatedBy: .newlines)
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
        }
        return lines
    }
}

struct Structure {
    let count: Int
    let width: Double
    let height: Double
}

final class Check {
    let appURL: URL
    let version: String
    let input: URL
    let output: URL
    let temporary: URL
    let scratch: URL
    let previousApplication: NSRunningApplication?
    let stem = "peitho-keyx-check-" + UUID().uuidString.lowercased()
    var application: NSRunningApplication?
    var launchedKeynote = false
    var documentName: String?
    var openRequested = false
    var initialPanelVisible: Bool?
    var originalMainWindow: AXUIElement?
    var restoreFailures: [String] = []
    var warningsStatus: Int32 = 0
    var cleanupStatus: Int32 = 0
    var warningLines: [String] = []
    var manualReasons: [String] = []

    init(appURL: URL, version: String, input: URL, output: URL, temporary: URL) throws {
        self.appURL = appURL
        self.version = version
        self.input = input
        self.output = output
        self.temporary = temporary
        scratch = temporary.appendingPathComponent("scratch", isDirectory: true).appendingPathComponent(stem + ".keyx")
        previousApplication = NSWorkspace.shared.frontmostApplication
        try FileManager.default.createDirectory(at: scratch.deletingLastPathComponent(), withIntermediateDirectories: false)
        // Arm the wrapper's crash recovery BEFORE copying or opening anything.
        // The exact document name is data passed to osascript, never source.
        try write("""
            on run argv
                set scratchName to item 1 of argv
                with timeout of 60 seconds
                    if application \(appleString(appURL.path)) is running then
                        tell application \(appleString(appURL.path))
                            if exists document scratchName then
                                close document scratchName saving no
                            else if exists document (scratchName & ".keyx") then
                                close document (scratchName & ".keyx") saving no
                            end if
                        end tell
                    end if
                end timeout
            end run
            """, to: temporary.appendingPathComponent("close-scratch.applescript"))
        try rememberDocumentName(stem)
    }

    func rememberDocumentName(_ name: String) throws {
        try write(name + "\n", to: temporary.appendingPathComponent("scratch-document-name"))
    }

    func script(_ body: String, label: String, seconds: TimeInterval = operationTimeout,
                ignoringSignals: Bool = false) throws -> String {
        let source = """
        with timeout of \(max(1, Int(seconds))) seconds
            if application \(appleString(appURL.path)) is running then
                tell application \(appleString(appURL.path))
                    if (version as text) is not "16" and (version as text) does not start with "16." then error "Refusing to script a Keynote version other than 16."
                    \(body)
                end tell
            else
                error "Keynote is no longer running"
            end if
        end timeout
        """
        let file = temporary.appendingPathComponent("operation.applescript")
        try write(source, to: file)
        return try runProcess(URL(fileURLWithPath: "/usr/bin/osascript"), [file.path], directory: temporary,
                              deadline: Deadline(label, seconds: seconds, ignoringSignals: ignoringSignals))
    }

    func verify(_ app: NSRunningApplication) throws {
        guard app.processIdentifier > 0, app.bundleIdentifier == keynoteBundleID,
              app.bundleURL?.resolvingSymlinksInPath() == appURL else {
            throw CheckError(description: "LaunchServices did not return the selected Keynote 16 application.", status: 2)
        }
    }

    func open() throws {
        try FileManager.default.copyItem(at: input, to: scratch)
        // Starting the selected app first lets us remember panel visibility
        // BEFORE import can automatically show it. Never quit any instance.
        application = NSRunningApplication.runningApplications(withBundleIdentifier: keynoteBundleID)
            .first { $0.bundleURL?.resolvingSymlinksInPath() == appURL }
        if application == nil {
            let pending = Pending<NSRunningApplication>()
            let configuration = NSWorkspace.OpenConfiguration()
            configuration.activates = false
            NSWorkspace.shared.openApplication(at: appURL, configuration: configuration) { pending.finish($0, $1) }
            // Await the launch even on a signal so cleanup knows its PID.
            application = try pending.wait(Deadline("Launch Keynote 16", ignoringSignals: true))
            launchedKeynote = true
        }
        try verify(application!)
        let countText = try script("activate\ndelay 0.5\nreturn count of documents",
                                   label: "Activate Keynote before reading its windows").trimmingCharacters(in: .whitespacesAndNewlines)
        guard let existingCount = Int(countText), existingCount >= 0 else {
            throw CheckError(description: "Keynote returned an invalid existing-document count.")
        }
        if AXIsProcessTrusted() {
            let ax = Accessibility(pid: application!.processIdentifier, deadline: Deadline("Remember Warnings visibility"))
            // Snapshot BEFORE import, after activation/settling. An enabled
            // menu reports logical state even when AppKit hides the window.
            // With no enabled item, count a bare floating panel as visible.
            do { initialPanelVisible = try ax.initialWarningsVisibility(keynote: application!) }
            catch {
                try checkSignal()
                restoreFailures.append("Cannot read original Warnings visibility: \(error)")
            }
            // An app with no documents may have a transient chooser window.
            // Remember a document's AX element only when a document exists.
            if existingCount > 0 {
                do {
                    guard let window = try ax.mainWindow() else {
                        throw CheckError(description: "The original document's main window is unavailable.")
                    }
                    originalMainWindow = window
                } catch {
                    try checkSignal()
                    restoreFailures.append("Cannot restore the previous Keynote window: \(error)")
                }
            }
        }
        try checkSignal()
        let pending = Pending<NSRunningApplication>()
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.addsToRecentItems = false
        openRequested = true
        NSWorkspace.shared.open([scratch], withApplicationAt: appURL, configuration: configuration) { pending.finish($0, $1) }
        let openedBy = try pending.wait(Deadline("Open scratch copy", ignoringSignals: true))
        try verify(openedBy)
        guard openedBy.processIdentifier == application!.processIdentifier else {
            throw CheckError(description: "Keynote opened the scratch copy in an unexpected instance.")
        }
        let deadline = Deadline("Find scratch document")
        while documentName == nil {
            try deadline.check()
            let name = try script("""
                if exists document \(appleString(stem)) then return name of document \(appleString(stem))
                if exists document \(appleString(scratch.lastPathComponent)) then return name of document \(appleString(scratch.lastPathComponent))
                return ""
                """, label: deadline.label, seconds: deadline.remaining).trimmingCharacters(in: .newlines)
            if !name.isEmpty {
                documentName = name
                try rememberDocumentName(name)
            } else { tick() }
        }
        diagnostic("Keynote \(version): \(appURL.path); scratch document: \(documentName!)")
    }

    func frontmost() throws -> AXUIElement? {
        _ = try script("activate", label: "Activate scratch document application")
        guard AXIsProcessTrusted(), let app = application else { return nil }
        let ax = Accessibility(pid: app.processIdentifier, deadline: Deadline("Make scratch window main"))
        var nextRaise: TimeInterval = 0
        while true {
            try ax.deadline.check()
            let matches = try ax.windows().filter {
                try ax.string($0, kAXSubroleAttribute) == kAXStandardWindowSubrole
                    && ax.string($0, kAXTitleAttribute)?.contains(stem) == true
            }
            guard matches.count <= 1 else { throw CheckError(description: "The scratch document window is ambiguous.") }
            if let window = matches.first {
                if ProcessInfo.processInfo.systemUptime >= nextRaise {
                    try ax.raiseWindow(window)
                    nextRaise = ProcessInfo.processInfo.systemUptime + 1
                }
                if let main = try ax.mainWindow(), CFEqual(main, window) { return window }
            }
            tick()
        }
    }

    func structure() throws -> Structure {
        let d = "document " + appleString(documentName!)
        let header = try script("""
            set d to \(d)
            set report to "Keynote version: " & (version as text) & linefeed
            set report to report & "document width: " & (width of d) & linefeed & "document height: " & (height of d) & linefeed
            set report to report & "slide count: " & (count of slides of d) & linefeed
            set report to report & "layout count: " & (count of slide layouts of d) & linefeed
            repeat with l in slide layouts of d
                set report to report & "layout: " & (name of l) & linefeed
            end repeat
            return report
            """, label: "Read document structure")
        let file = output.appendingPathComponent("structure.txt")
        try write(header, to: file)
        func number(_ field: String) -> Double? {
            header.components(separatedBy: .newlines).first { $0.hasPrefix(field + ": ") }
                .flatMap { Double($0.dropFirst(field.count + 2)) }
        }
        guard let count = number("slide count"), count.isFinite, count > 0,
              count.rounded() == count, count < Double(Int.max),
              let width = number("document width"), width.isFinite, width > 0,
              let height = number("document height"), height.isFinite, height > 0 else {
            throw CheckError(description: "Keynote returned an invalid document size or slide count.")
        }
        let handle = try FileHandle(forWritingTo: file)
        defer { try? handle.close() }
        try handle.seekToEnd()
        for index in 1...Int(count) {
            let report = try script("""
                set s to slide \(index) of \(d)
                set report to linefeed & "slide \(index)" & linefeed
                set report to report & "base layout: " & (name of base layout of s) & linefeed
                set report to report & "title showing: " & (title showing of s) & linefeed
                set report to report & "text item count: " & (count of text items of s) & linefeed
                set itemIndex to 0
                repeat with t in text items of s
                    set itemIndex to itemIndex + 1
                    set report to report & "text item " & itemIndex & linefeed
                    set report to report & "  text: [" & (object text of t as text) & "]" & linefeed
                    set report to report & "  font: " & (font of object text of t as text) & linefeed
                    set report to report & "  font size: " & (size of object text of t as text) & linefeed
                    set xy to position of t
                    set report to report & "  position: " & (item 1 of xy) & ", " & (item 2 of xy) & linefeed
                    set report to report & "  size: " & (width of t) & " x " & (height of t) & linefeed
                end repeat
                set report to report & "image count: " & (count of images of s) & linefeed
                set report to report & "presenter notes: [" & (presenter notes of s as text) & "]" & linefeed
                return report
                """, label: "Read slide \(index) structure")
            try handle.write(contentsOf: Data(report.utf8))
        }
        return Structure(count: Int(count), width: width, height: height)
    }

    func manual(_ reason: String, lines: [String]? = nil, capture: Bool = true) throws {
        warningsStatus = 4
        if let lines { warningLines = lines }
        let singleLine = reason.components(separatedBy: .newlines).filter { !$0.isEmpty }.joined(separator: " ")
        if !manualReasons.contains(singleLine) { manualReasons.append(singleLine) }
        // Emit one concise console diagnostic after cleanup. Retain any extra
        // restoration details in the artifact without printing the reason twice.
        try write((warningLines + manualReasons.map { "manual warnings inspection required: " + $0 }).joined(separator: "\n") + "\n",
                  to: output.appendingPathComponent("warnings.txt"))
        if capture { captureWindows() }
    }

    func warnings() throws {
        var lines: [String] = []
        do {
            let window = try frontmost()
            guard AXIsProcessTrusted(), let window else {
                throw CheckError(description: "Accessibility is not trusted (AXIsProcessTrusted() = false); no permission prompt was requested.")
            }
            // The follow deadline starts only after the window exists and
            // AXMainWindow confirms that this exact scratch window is main.
            let follow = Accessibility(pid: application!.processIdentifier,
                                       deadline: Deadline("Follow scratch Warnings panel", seconds: 10))
            try follow.followScratchPanel(stem: stem, window: window, keynote: application!)
            let ax = Accessibility(pid: application!.processIdentifier, deadline: Deadline("Read Warnings panel"))
            var previous: [String]?
            var stableSince = ProcessInfo.processInfo.systemUptime
            while true {
                try ax.deadline.check()
                let panels = try ax.panels(stem: stem)
                if panels.count == 1 {
                    lines = try ax.content(panels[0])
                    if previous != lines { previous = lines; stableSince = ProcessInfo.processInfo.systemUptime }
                    if !lines.isEmpty && ProcessInfo.processInfo.systemUptime - stableSince >= 1 { break }
                } else {
                    let titles = try ax.panels().compactMap { try ax.string($0, kAXTitleAttribute) }
                    let observed = titles.isEmpty ? "<none>" : titles.joined(separator: ", ")
                    throw CheckError(description: "Warnings panel did not follow the scratch document; observed Warnings panel title: \(observed)" + inactiveKeynoteSuffix(application))
                }
                tick()
            }
            warningLines = lines
            try write(lines.joined(separator: "\n") + "\n", to: output.appendingPathComponent("warnings.txt"))
            warningsStatus = classifyWarnings(lines)
            if warningsStatus == 3 {
                diagnostic(lines.joined(separator: "\n"))
            } else if warningsStatus == 4 {
                try manual("Panel structure or text does not match Measurement 6.", lines: lines)
            }
        } catch {
            try checkSignal()
            try manual(String(describing: error), lines: lines)
        }
    }

    // Enumerate only our PID's uniquely named document/panel windows, then
    // capture each by window ID in screencapture's own window-server session.
    func captureWindows() {
        var log: [String] = []
        defer { try? write(log.joined(separator: "\n") + "\n", to: output.appendingPathComponent("capture.txt")) }
        guard let app = application else { log.append("No Keynote PID was returned."); return }
        guard CGPreflightScreenCaptureAccess() else {
            log.append("Window PNGs unavailable: Screen Recording permission is not already granted. No prompt requested.")
            return
        }
        guard let windows = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
            log.append("Cannot enumerate Keynote window IDs.")
            return
        }
        let own = windows.filter {
            ($0[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value == app.processIdentifier
                && ($0[kCGWindowName as String] as? String)?.contains(stem) == true
        }
        for (name, panel) in [("document-window.png", false), ("warnings-window.png", true)] {
            let matches = own.filter {
                let title = $0[kCGWindowName as String] as? String ?? ""
                return isWarningsTitle(title) == panel
            }
            guard matches.count == 1,
                  let id = (matches[0][kCGWindowNumber as String] as? NSNumber)?.uint32Value, id > 0 else {
                log.append("\(name): expected one matching Keynote window, found \(matches.count).")
                continue
            }
            do {
                let file = output.appendingPathComponent(name)
                _ = try runProcess(URL(fileURLWithPath: "/usr/sbin/screencapture"),
                                   ["-x", "-l", String(id), file.path], directory: temporary,
                                   deadline: Deadline("Capture Keynote window \(id)"))
                guard FileManager.default.fileExists(atPath: file.path) else {
                    throw CheckError(description: "screencapture returned without writing a PNG.")
                }
                log.append("\(name): Keynote PID \(app.processIdentifier), window ID \(id).")
            } catch { log.append("\(name): capture failed: \(error)") }
        }
    }

    func compare(deck: URL, binary: URL, structure: Structure) throws {
        let imagesDirectory = output.appendingPathComponent("keynote", isDirectory: true)
        // Keynote's slide-images exporter creates the destination directory.
        _ = try script("""
            export document \(appleString(documentName!)) to POSIX file \(appleString(imagesDirectory.path)) as slide images with properties {image format:PNG, skipped slides:true, all stages:false}
            """, label: "Export Keynote slide PNGs")
        guard let enumerator = FileManager.default.enumerator(at: imagesDirectory, includingPropertiesForKeys: [.isRegularFileKey]) else {
            throw CheckError(description: "Keynote did not create its slide-image directory.")
        }
        let images = try enumerator.compactMap { item -> URL? in
            guard let url = item as? URL, url.pathExtension.lowercased() == "png",
                  try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else { return nil }
            return url
        }.sorted {
            $0.path.compare($1.path, options: [.numeric, .caseInsensitive], locale: Locale(identifier: "en_US_POSIX")) == .orderedAscending
        }
        guard images.count == structure.count else {
            throw CheckError(description: "Slide-count mismatch: Keynote reports \(structure.count), exported \(images.count) PNGs.")
        }
        let reference = output.appendingPathComponent("reference.pdf")
        _ = try runProcess(binary, ["export", "pdf", deck.path, "-o", reference.path], directory: temporary,
                           deadline: Deadline("Peitho PDF export"))
        guard let pdf = PDFDocument(url: reference) else { throw CheckError(description: "Cannot read Peitho reference.pdf.") }
        try renderComparisons(pdf: pdf, images: images, structure: structure, output: output)
        diagnostic("Wrote \(images.count) comparisons: PDF left, Keynote right. Human inspection is required.")
    }

    func inspect(deck: URL?, binary: URL?) throws -> Int32 {
        // Installed before the open request: every Swift error or normal return
        // unwinds through this cleanup. The wrapper handles hard process exits.
        defer { cleanupStatus = cleanup() }
        do {
            try open()
            let structure = try structure()
            try warnings()
            if let deck, let binary { try compare(deck: deck, binary: binary, structure: structure) }
            return warningsStatus
        } catch {
            if receivedSignal == 0 { captureWindows() }
            throw error
        }
    }

    // Called on success, failure and handled HUP/INT/TERM. The only document
    // specifiers here are our UUID names: never enumerate/close other documents.
    func cleanup() -> Int32 {
        let restoreFocus = application.map {
            NSWorkspace.shared.frontmostApplication?.processIdentifier == $0.processIdentifier
        } ?? false
        defer {
            if launchedKeynote, application?.isTerminated == false {
                diagnostic("note: Keynote was left running")
            }
            if restoreFocus, let previousApplication, !previousApplication.isTerminated,
               previousApplication.bundleIdentifier != keynoteBundleID {
                previousApplication.activate(options: [])
            }
        }
        var status: Int32 = 0
        for failure in restoreFailures {
            try? manual(failure, capture: false)
            status = 4
        }
        if let app = application, !app.isTerminated, openRequested {
            do {
                _ = try script("""
                    repeat
                        if exists document \(appleString(stem)) then
                            close document \(appleString(stem)) saving no
                            return "closed"
                        end if
                        if exists document \(appleString(scratch.lastPathComponent)) then
                            close document \(appleString(scratch.lastPathComponent)) saving no
                            return "closed"
                        end if
                        if \(documentName != nil ? "true" : "false") then return "already closed"
                        delay 0.1
                    end repeat
                    """, label: "Close only scratch document without saving", ignoringSignals: true)
            } catch {
                diagnostic("Could not close the scratch document: \(error)")
                status = 1
            }
            do {
                let ax = Accessibility(pid: app.processIdentifier,
                                       deadline: Deadline("Restore previous Keynote window", seconds: 5, ignoringSignals: true))
                if let window = originalMainWindow {
                    if restoreFocus { app.activate(options: []) }
                    try ax.raiseWindow(window)
                }
            } catch {
                try? manual("Cannot restore the previous Keynote window: \(error)", capture: false)
                if status != 1 { status = 4 }
            }
            do {
                // Restore after closing our copy and raising the saved window.
                // An enabled menu is authoritative while documents remain.
                guard let visible = initialPanelVisible, AXIsProcessTrusted() else {
                    throw CheckError(description: "Original panel visibility cannot be restored without readable Accessibility state.")
                }
                let countText = try script("return count of documents", label: "Check remaining document count", ignoringSignals: true)
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                guard let count = Int(countText), count >= 0 else {
                    throw CheckError(description: "Keynote returned an invalid remaining-document count.")
                }
                if count == 0 && !app.isActive {
                    throw CheckError(description: "cannot verify Warnings panel visibility while Keynote is inactive")
                }
                let ax = Accessibility(pid: app.processIdentifier,
                                       deadline: Deadline("Restore Warnings visibility", seconds: 10, ignoringSignals: true))
                if count > 0 {
                    try ax.setLogicalWarningsVisibility(visible)
                } else if !visible {
                    try ax.hideWarnings()
                } else {
                    let note = "note: the empty Warnings panel that was showing before the run could not be reopened without a document"
                    let file = output.appendingPathComponent("warnings.txt")
                    let previous = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
                    try write(previous + note + "\n", to: file)
                    diagnostic(note)
                }
            } catch {
                if initialPanelVisible != nil || restoreFailures.isEmpty {
                    try? manual("Cannot restore Warnings visibility: \(error)" + inactiveKeynoteSuffix(app), capture: false)
                }
                if status != 1 { status = 4 }
            }
        }
        return status
    }
}

func renderComparisons(pdf: PDFDocument, images: [URL], structure: Structure, output: URL) throws {
    guard pdf.pageCount == images.count else {
        throw CheckError(description: "Slide-count mismatch: PDF has \(pdf.pageCount), Keynote has \(images.count).")
    }
    for (index, url) in images.enumerated() {
        try checkSignal()
        try autoreleasepool {
            guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
                  let image = CGImageSourceCreateImageAtIndex(source, 0, nil), let page = pdf.page(at: index) else {
                throw CheckError(description: "Cannot read slide/page \(index + 1).")
            }
            let width = image.width, height = image.height
            let box = page.bounds(for: .mediaBox)
            let rotated = abs(page.rotation % 180) == 90
            let pageWidth = rotated ? box.height : box.width
            let pageHeight = rotated ? box.width : box.height
            let ratio = Double(width) / Double(height)
            // Geometry tolerance only (0.5%); never a pixel-difference metric.
            guard pageWidth > 0, pageHeight > 0,
                  abs(ratio / (structure.width / structure.height) - 1) <= 0.005,
                  abs(ratio / (pageWidth / pageHeight) - 1) <= 0.005 else {
                throw CheckError(description: "Aspect-ratio mismatch on slide \(index + 1): Keynote \(width)x\(height), document \(structure.width)x\(structure.height), PDF \(pageWidth)x\(pageHeight).")
            }
            let divider = 1
            guard let context = CGContext(data: nil, width: width * 2 + divider, height: height, bitsPerComponent: 8,
                                          bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
                throw CheckError(description: "Cannot allocate comparison bitmap for slide \(index + 1).")
            }
            context.setFillColor(CGColor(gray: 1, alpha: 1))
            context.fill(CGRect(x: 0, y: 0, width: width * 2 + divider, height: height))
            context.saveGState()
            context.clip(to: CGRect(x: 0, y: 0, width: width, height: height))
            context.scaleBy(x: CGFloat(width) / pageWidth, y: CGFloat(height) / pageHeight)
            // PDFKit's draw method accounts for page rotation and box origin.
            page.draw(with: .mediaBox, to: context)
            context.restoreGState()
            context.draw(image, in: CGRect(x: width + divider, y: 0, width: width, height: height))
            context.setFillColor(CGColor(gray: 0.5, alpha: 1))
            context.fill(CGRect(x: width, y: 0, width: divider, height: height))
            guard let comparison = context.makeImage() else { throw CheckError(description: "Cannot finish comparison bitmap.") }
            try savePNG(comparison, to: output.appendingPathComponent(String(format: "compare-%02d.png", index + 1)))
        }
    }
}

func savePNG(_ image: CGImage, to url: URL) throws {
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
        throw CheckError(description: "Cannot create \(url.path).")
    }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else { throw CheckError(description: "Cannot write \(url.path).") }
}

func main() -> Int32 {
    let args = Array(CommandLine.arguments.dropFirst())
    var check: Check?
    var status: Int32 = 0
    do {
        guard let stateDirectory = ProcessInfo.processInfo.environment["PEITHO_KEYX_CHECK_STATE_DIR"], !stateDirectory.isEmpty,
              args.count >= (args.first == "compare" ? 4 : 3) else {
            throw CheckError(description: "Run this check through scripts/keyx-keynote-check.sh.", status: 2)
        }
        // Connect to the window server before any window metadata/preflight
        // calls. Actual screenshots are delegated to /usr/sbin/screencapture.
        _ = NSApplication.shared
        let input = URL(fileURLWithPath: args[1]).standardizedFileURL
        let output = URL(fileURLWithPath: args.last!).standardizedFileURL
        guard input.pathExtension.lowercased() == "keyx", FileManager.default.isReadableFile(atPath: input.path) else {
            throw CheckError(description: "FILE must be a readable .keyx: \(input.path)", status: 2)
        }
        var deck: URL?
        var binary: URL?
        if args[0] == "compare" {
            deck = URL(fileURLWithPath: args[2]).standardizedFileURL
            let configured = ProcessInfo.processInfo.environment["PEITHO_BIN"]
            binary = URL(fileURLWithPath: configured.flatMap { $0.isEmpty ? nil : $0 } ?? "target/debug/peitho").standardizedFileURL
            let regular = (try? binary!.resolvingSymlinksInPath().resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true
            guard FileManager.default.isReadableFile(atPath: deck!.path), regular,
                  FileManager.default.isExecutableFile(atPath: binary!.path) else {
                throw CheckError(description: "compare requires a readable DECK and regular executable PEITHO_BIN (default target/debug/peitho).", status: 2)
            }
        }
        var isDirectory: ObjCBool = false
        if FileManager.default.fileExists(atPath: output.path, isDirectory: &isDirectory) {
            guard isDirectory.boolValue, try FileManager.default.contentsOfDirectory(atPath: output.path).isEmpty else {
                throw CheckError(description: "OUTDIR must be new or empty so artifacts cannot be confused with an older run: \(output.path)", status: 2)
            }
        } else { try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true) }
        let (app, version) = try keynote16()
        let session = try Check(appURL: app, version: version, input: input, output: output,
                                temporary: URL(fileURLWithPath: stateDirectory, isDirectory: true))
        check = session
        status = try session.inspect(deck: deck, binary: binary)
    } catch {
        diagnostic(String(describing: error))
        status = (error as? CheckError)?.status ?? 1
    }
    if let check {
        let cleanup = check.cleanupStatus
        if cleanup == 1 && status < 128 { status = 1 }
        else if cleanup == 4 && (status == 0 || status == 3) { status = 4 }
        if let reason = check.manualReasons.first { diagnostic("manual warnings inspection required: \(reason)") }
    }
    if receivedSignal != 0 { return 128 + receivedSignal }
    return status
}

for number in [SIGHUP, SIGINT, SIGTERM] {
    signal(number) { receivedSignal = $0 }
}
exit(main())
