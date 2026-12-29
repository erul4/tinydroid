// AppKit shell for the shared TinyDroid display. Build with Swift 5 language mode.
import AppKit
import WebKit
import UniformTypeIdentifiers

// Watch Android's existing atomic text clipboard store, away from the browser connection.
final class GuestClipboard {
    private let directory: URL
    private let file: URL
    private let pasteboard: NSPasteboard
    private var watcher: DispatchSourceFileSystemObject?
    private struct Revision: Equatable {
        let device: dev_t
        let inode: ino_t
        let seconds: Int
        let nanoseconds: Int

        init(_ st: stat) {
            device = st.st_dev
            inode = st.st_ino
            seconds = st.st_mtimespec.tv_sec
            nanoseconds = st.st_mtimespec.tv_nsec
        }
    }
    private var seen: Revision?

    init(directory: URL, pasteboard: NSPasteboard) {
        self.directory = directory
        file = directory.appendingPathComponent("clip")
        self.pasteboard = pasteboard
    }

    func start() {
        guard watcher == nil else { return }
        let fd = open(directory.path, O_EVTONLY | O_DIRECTORY | O_CLOEXEC)
        guard fd >= 0 else { return }
        // A clip that already existed on launch or while unfocused is not a new Copy.
        var st = stat()
        seen = lstat(file.path, &st) == 0 ? Revision(st) : nil
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: .write, queue: .main)
        source.setEventHandler { [weak self] in self?.sync() }
        source.setCancelHandler { close(fd) }
        watcher = source
        source.resume()
    }

    func stop(flush: Bool = false) {
        guard let watcher else { return }
        if flush { sync() }
        self.watcher = nil
        watcher.cancel()
    }

    private func sync() {
        guard watcher != nil else { return }
        let fd = open(file.path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK)
        guard fd >= 0 else { if errno == ENOENT { seen = nil }; return }
        let input = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? input.close() }
        var st = stat()
        guard fstat(fd, &st) == 0, st.st_mode & S_IFMT == S_IFREG else { return }
        let revision = Revision(st)
        guard revision != seen else { return }
        seen = revision
        let maxBytes = 1_048_576
        guard st.st_size > 0, st.st_size <= maxBytes,
              let data = try? input.read(upToCount: maxBytes + 1),
              data.count == st.st_size,
              let text = String(data: data, encoding: .utf8), !text.isEmpty else { return }
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }

    deinit { stop() }
}

final class WindowApp: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler, NSToolbarDelegate {
    let child = Process()
    let output = Pipe()
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 405, height: 720),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
    let web = WKWebView()
    let toolbar = NSToolbar(identifier: "TinyDroid.Controls")
    let url: URL
    var pageURL: URL {
        var page = URLComponents(url: url, resolvingAgainstBaseURL: false)!
        page.query = "native=1"
        return page.url!
    }
    var pending = Data()
    var guestClipboard: GuestClipboard?
    private var guestSize: NSSize?
    var loaded = false
    var closing = false
    var exitCode: Int32 = 0

    init(_ binary: String, _ port: UInt16, _ args: [String]) {
        url = URL(string: "http://127.0.0.1:\(port)/")!
        super.init()
        child.executableURL = URL(fileURLWithPath: binary)
        child.arguments = args + ["--serve", String(port)]
        child.standardOutput = output
        var environment = ProcessInfo.processInfo.environment
        environment["TINYDROID_WINDOW_CLIPBOARD"] = "1"
        child.environment = environment
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        web.navigationDelegate = self
        web.configuration.userContentController.add(self, name: "guestSize")
        window.delegate = self
        window.title = "TinyDroid — Android Emulator"
        window.toolbarStyle = .unifiedCompact
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.sizeMode = .regular
        window.toolbar = toolbar
        installMenus()
        window.contentView = web
        window.backgroundColor = .black
        web.underPageBackgroundColor = window.backgroundColor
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
            if line.hasPrefix("tinydroid-clipboard "), let directory = clipboardDirectory(line.dropFirst("tinydroid-clipboard ".count)) {
                guestClipboard = GuestClipboard(directory: directory, pasteboard: .general)
                if window.isKeyWindow { guestClipboard?.start() }
            }
            if line == "http://localhost:\(url.port!)/" {
                loaded = true
                pending.removeAll()
                web.load(URLRequest(url: pageURL))
                return
            }
        }
        if pending.count > 4096 { pending.removeAll() }
    }

    private func clipboardDirectory(_ encoded: Substring) -> URL? {
        guard encoded.count.isMultiple(of: 2) else { return nil }
        var bytes: [UInt8] = []
        var start = encoded.startIndex
        while start != encoded.endIndex {
            let end = encoded.index(start, offsetBy: 2)
            guard let byte = UInt8(encoded[start..<end], radix: 16), byte != 0 else { return nil }
            bytes.append(byte)
            start = end
        }
        guard let path = String(bytes: bytes, encoding: .utf8), path.hasPrefix("/") else { return nil }
        return URL(fileURLWithPath: path, isDirectory: true)
    }

    func installMenus() {
        let menu = NSMenu()
        let appItem = NSMenuItem()
        let appMenu = NSMenu(title: "TinyDroid")
        appMenu.addItem(withTitle: "Quit TinyDroid", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu
        menu.addItem(appItem)
        let editItem = NSMenuItem()
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Paste into Android", action: #selector(pasteIntoAndroid(_:)), keyEquivalent: "v").target = self
        editItem.submenu = edit
        menu.addItem(editItem)
        NSApp.mainMenu = menu
    }

    @objc func pasteIntoAndroid(_ sender: Any?) {
        guard window.isKeyWindow, web.url == pageURL, !web.isLoading,
              let text = NSPasteboard.general.string(forType: .string), !text.isEmpty else { return }
        // The display server accepts WebSocket input frames up to 65535 bytes.
        guard text.utf8.count <= 65535 - 2 else { NSSound.beep(); return }
        web.callAsyncJavaScript("return window.tinyDroidPaste(text)", arguments: ["text": text],
                                in: nil, in: .page) { result in
            guard case .success(let value) = result, value as? Bool == true else { NSSound.beep(); return }
        }
    }

    func saveScreenshot() {
        guard web.url == pageURL else { return }
        web.evaluateJavaScript("document.getElementById('c').toDataURL('image/png').split(',')[1]") { result, _ in
            guard let encoded = result as? String, let data = Data(base64Encoded: encoded) else { return }
            let panel = NSSavePanel()
            panel.nameFieldStringValue = "tinydroid.png"
            panel.allowedContentTypes = [.png]
            panel.beginSheetModal(for: self.window) { response in
                guard response == .OK, let path = panel.url else { return }
                do { try data.write(to: path, options: .atomic) }
                catch { NSApp.presentError(error) }
            }
        }
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.init("home"), .init("back"), .flexibleSpace, .init("keyboard"), .init("paste"), .init("rotate"), .init("screenshot"), .init("fullscreen")]
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarAllowedItemIdentifiers(toolbar)
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier,
                 willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        let items: [String: (String, String, String)] = [
            "home": ("Home", "Go to Android home", "house.fill"),
            "back": ("Back", "Android back", "chevron.left"),
            "keyboard": ("Keyboard", "Show Android keyboard", "keyboard"),
            "paste": ("Paste", "Paste text into Android", "clipboard"),
            "rotate": ("Rotate", "Rotate device", "rotate.right"),
            "screenshot": ("Screenshot", "Save screenshot", "camera"),
            "fullscreen": ("Full Screen", "Enter full screen", "arrow.up.left.and.arrow.down.right")
        ]
        guard let (label, tip, symbol) = items[id.rawValue] else { return nil }
        let item = NSToolbarItem(itemIdentifier: id)
        item.label = label
        item.paletteLabel = label
        item.toolTip = tip
        item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
        item.target = self
        item.action = #selector(control(_:))
        return item
    }

    @objc func control(_ item: NSToolbarItem) {
        switch item.itemIdentifier.rawValue {
        case "home": web.evaluateJavaScript("document.querySelector('[data-k=\\\"3\\\"]').click()")
        case "back": web.evaluateJavaScript("document.querySelector('[data-k=\\\"4\\\"]').click()")
        case "keyboard": web.evaluateJavaScript("document.getElementById('kb').click()")
        case "paste": pasteIntoAndroid(item)
        case "rotate": web.evaluateJavaScript("document.getElementById('r').click()")
        case "screenshot": saveScreenshot()
        case "fullscreen": window.toggleFullScreen(nil)
        default: break
        }
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.name == "guestSize", message.frameInfo.isMainFrame,
              message.frameInfo.request.url == pageURL,
              let size = message.body as? [Int], size.count == 2,
              size.allSatisfy({ (1...65535).contains($0) }) else { return }
        let next = NSSize(width: size[0], height: size[1])
        guard next != guestSize else { return }
        guestSize = next
        fitGuest()
    }

    private func fitGuest() {
        guard let guestSize, !window.styleMask.contains(.fullScreen),
              let screen = window.screen ?? NSScreen.main else { return }
        let frame = window.frame
        let visible = screen.visibleFrame
        let chrome = NSSize(width: frame.width - web.bounds.width, height: frame.height - web.bounds.height)
        let fit = min((visible.width - chrome.width) / guestSize.width,
                      (visible.height - chrome.height) / guestSize.height)
        guard fit > 0 else { return }
        let minScale = min(fit, 300 / min(guestSize.width, guestSize.height))
        let oldLongEdge = max(web.bounds.width, web.bounds.height)
        let scale = max(minScale, min(fit, oldLongEdge / max(guestSize.width, guestSize.height)))
        window.contentAspectRatio = guestSize
        window.contentMinSize = NSSize(width: guestSize.width * minScale, height: guestSize.height * minScale)
        let width = guestSize.width * scale + chrome.width
        let height = guestSize.height * scale + chrome.height
        let x = max(visible.minX, min(visible.maxX - width, frame.midX - width / 2))
        let y = max(visible.minY, min(visible.maxY - height, frame.midY - height / 2))
        window.setFrame(NSRect(x: x, y: y, width: width, height: height), display: true)
    }

    func windowDidExitFullScreen(_ notification: Notification) { fitGuest() }
    func windowDidChangeScreen(_ notification: Notification) { fitGuest() }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(action.targetFrame?.isMainFrame == true && action.request.url == pageURL ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        fputs("TinyDroid window navigation failed: \(error)\n", stderr)
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        window.close()
        return .terminateCancel
    }

    func windowDidBecomeKey(_ notification: Notification) { guestClipboard?.start() }
    func windowDidResignKey(_ notification: Notification) { guestClipboard?.stop(flush: true) }

    func windowWillClose(_ notification: Notification) {
        web.configuration.userContentController.removeScriptMessageHandler(forName: "guestSize")
        guestClipboard?.stop(flush: true)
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
