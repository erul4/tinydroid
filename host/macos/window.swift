// AppKit shell for the shared TinyDroid display. Build with Swift 5 language mode.
import AppKit
import WebKit

final class WindowApp: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate {
    let child = Process()
    let output = Pipe()
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 480, height: 760),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
    let web = WKWebView()
    let url: URL
    var pending = Data()
    var loaded = false
    var closing = false
    var exitCode: Int32 = 0

    init(_ binary: String, _ port: UInt16, _ args: [String]) {
        url = URL(string: "http://127.0.0.1:\(port)/")!
        super.init()
        child.executableURL = URL(fileURLWithPath: binary)
        child.arguments = args + ["--serve", String(port)]
        child.standardOutput = output
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        web.navigationDelegate = self
        window.delegate = self
        window.title = "TinyDroid"
        window.contentView = web
        window.minSize = NSSize(width: 320, height: 420)
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        output.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let bytes = handle.availableData
            if bytes.isEmpty { handle.readabilityHandler = nil; return }
            DispatchQueue.main.async { self?.received(bytes) }
        }
        child.terminationHandler = { [weak self] process in
            DispatchQueue.main.async {
                guard let self else { return }
                if !self.closing {
                    self.exitCode = process.terminationStatus == 0 ? 1 : process.terminationStatus
                    self.closing = true
                }
                NSApp.stop(nil)
                // Wake AppKit if it is waiting for the next event.
                NSApp.postEvent(NSEvent.otherEvent(with: .applicationDefined, location: .zero,
                    modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
                    subtype: 0, data1: 0, data2: 0)!, atStart: false)
            }
        }
        do { try child.run() }
        catch { fputs("Cannot start TinyDroid: \(error)\n", stderr); exit(1) }
    }

    func received(_ bytes: Data) {
        FileHandle.standardOutput.write(bytes)
        guard !loaded, !closing else { return }
        pending.append(bytes)
        while let end = pending.firstIndex(of: 10) {
            let line = String(decoding: pending[..<end], as: UTF8.self)
            pending.removeSubrange(...end)
            if line == "http://localhost:\(url.port!)/" {
                loaded = true
                pending.removeAll()
                web.load(URLRequest(url: url))
                return
            }
        }
        if pending.count > 4096 { pending.removeAll() }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let target = action.request.url
        decisionHandler(target?.scheme == url.scheme && target?.host == url.host &&
                        target?.port == url.port ? .allow : .cancel)
    }

    func windowWillClose(_ notification: Notification) {
        closing = true
        if child.isRunning { child.terminate() }
    }
}

let argv = Array(CommandLine.arguments.dropFirst())
guard argv.count >= 2, let port = UInt16(argv[1]), port > 0,
      !argv.dropFirst(2).contains(where: { ["--serve", "--fds", "--script"].contains($0) }) else {
    fputs("usage: tinydroid-window BIN PORT [APK] [--sys IMAGE] [--data DIR]\n", stderr)
    exit(2)
}
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let delegate = WindowApp(argv[0], port, Array(argv.dropFirst(2)))
app.delegate = delegate
app.run()
exit(delegate.exitCode)
