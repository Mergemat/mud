import AppKit
import JavaScriptCore
import WebKit

typealias JSON = [String: Any]

let usage = """
Usage: ui/runner/run.sh EDITOR.html [--out PNG] [--width N] [--height N] [--scale 1|2]
       [--set id=value ...] [--script FILE.js] [--timeout SECONDS]
       ui/runner/run.sh EDITOR.html [--player] --sizes 640x400,900x560 [--canvas] [--shots DIR]
       ui/runner/run.sh PLAYER.html --player [--width N] [--height N] [--out FILE.png]
       ui/runner/run.sh PLAYER.html --play [--script FILE.js [--timeline]]
Render a Wave preview in a private WKWebView. Default viewport 900 x 560, timeout 15 s.
The script may be one expression or an async function body returning a JSON value.
"""

func finish(_ report: JSON) -> Never {
    let errors = report["errors"] as? [JSON] ?? []
    // Keep the report on one line so the CLI can distinguish a diagnostic
    // from any warnings the platform may also have written to stderr.
    var result: JSON = errors.isEmpty ? report : ["errors": errors, "error": errors[0]]
    result["ok"] = errors.isEmpty
    let stream = errors.isEmpty ? FileHandle.standardOutput : FileHandle.standardError
    do {
        var data = try JSONSerialization.data(withJSONObject: result, options: [.sortedKeys, .withoutEscapingSlashes])
        data.append(10)
        try stream.write(contentsOf: data)
    } catch {
        fputs("{\"ok\":false,\"error\":{\"code\":\"UI_JSON\",\"message\":\"Could not write report\"}}\n", stderr)
        exit(1)
    }
    exit(errors.isEmpty ? 0 : 1)
}

func fail(_ code: String, _ message: String) -> Never {
    finish(["errors": [["code": code, "message": message]]])
}

func read(_ path: String) -> String {
    let url = URL(fileURLWithPath: path)
    do {
        guard try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
            fail("UI_IO", "Expected a regular file at \(path)")
        }
        return try String(contentsOf: url, encoding: .utf8)
    } catch { fail("UI_IO", "\(path) — \(error.localizedDescription)") }
}

struct Options {
    var width = 900
    var height = 560
    var sizes: [(Int, Int)] = []
    var shots: URL?
    var canvas = false
    var replayTime: Double?
    var history: Double?
    var scale = 2
    var timeout = 15.0
    var play = false
    var player = false
    var changes: [JSON] = []
    var output: URL?
    let inputPath: String
    let scriptPath: String?
    let html: String
    let test: String?
    let probe: String
    var timeline = false
    var exportWAV: [String:String] = [:]

    init() {
        var args = CommandLine.arguments.dropFirst().makeIterator()
        guard let pageJS = args.next() else { fail("UI_USAGE", usage) }
        var file: String?
        var script: String?
        var bridge: String?
        while let arg = args.next() {
            func value() -> String {
                guard let s = args.next(), !s.isEmpty, !s.hasPrefix("--") else {
                    fail("UI_USAGE", "Missing value for \(arg)")
                }
                return s
            }
            switch arg {
            case "--help", "-h": print(usage); exit(0)
            case "--json": continue
            case "--play": play = true
            case "--timeline": timeline = true
            case "--export-input", "--export-reference":
                let file = URL(fileURLWithPath: value())
                let info = try? file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
                guard info?.isRegularFile == true, info?.fileSize == 88258,
                      let data = try? Data(contentsOf: file), data.count == 88258 else {
                    fail("UI_IO", "Expected the 11,025-frame stereo WAV validation fixture")
                }
                exportWAV[arg == "--export-input" ? "input" : "reference"] = data.base64EncodedString()
            case "--player": player = true
            case "--shots": shots = URL(fileURLWithPath: value(), isDirectory: true)
            case "--canvas": canvas = true
            case "--time", "--history":
                let maxTime = arg == "--time" ? 30.0 : 6.0
                guard let t = Double(value()), t > 0, t <= maxTime else {
                    fail("UI_USAGE", "Expected positive \(arg) up to \(maxTime) seconds")
                }
                if arg == "--time" { replayTime = t } else { history = t }
            case "--sizes":
                for item in value().components(separatedBy: ",") {
                    let size = item.components(separatedBy: "x")
                    guard sizes.count < 12, size.count == 2,
                          let w = Int(size[0]), let h = Int(size[1]),
                          (1...4096).contains(w), (1...4096).contains(h) else {
                        fail("UI_USAGE", "Use up to 12 sizes like 640x400,900x560")
                    }
                    sizes.append((w,h))
                }
            case "--width", "--height":
                guard let n = Int(value()), (1...4096).contains(n) else {
                    fail("UI_USAGE", "\(arg) must be an integer between 1 and 4096")
                }
                if arg == "--width" { width = n } else { height = n }
            case "--scale":
                guard let n = Int(value()), (1...2).contains(n) else {
                    fail("UI_USAGE", "--scale must be 1 or 2")
                }
                scale = n
            case "--timeout":
                guard let seconds = Double(value()), (0.1...300).contains(seconds) else {
                    fail("UI_USAGE", "--timeout must be between 0.1 and 300 seconds")
                }
                timeout = seconds
            case "--set":
                let pair = value().split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
                guard pair.count == 2, !pair[0].isEmpty, !pair[1].isEmpty else {
                    fail("UI_USAGE", "Expected --set id=value")
                }
                if let n = Double(pair[1]) {
                    guard n.isFinite else { fail("UI_USAGE", "Expected a finite value") }
                    changes.append(["id": String(pair[0]), "value": n])
                } else {
                    changes.append(["id": String(pair[0]), "value": String(pair[1])])
                }
            case "--script": script = value()
            case "--bridge": bridge = value()
            case "--out":
                let url = URL(fileURLWithPath: value())
                guard url.pathExtension.lowercased() == "png" else { fail("UI_USAGE", "--out requires a .png path") }
                output = url
            default:
                guard !arg.hasPrefix("-"), file == nil else { fail("UI_USAGE", "Unexpected argument '\(arg)'\n\(usage)") }
                file = arg
            }
        }
        guard let file else { fail("UI_USAGE", usage) }
        if !exportWAV.isEmpty && (!play || exportWAV.count != 2) {
            fail("UI_USAGE", "Export validation needs --play and both reference files")
        }
        if timeline && (!play || script == nil) {
            fail("UI_USAGE", "--timeline requires --play and --script")
        }
        if shots != nil && sizes.isEmpty { fail("UI_USAGE", "--shots requires --sizes") }
        if canvas && play { fail("UI_USAGE", "--canvas is for snapshot checks") }
        if history != nil || replayTime != nil {
            if !player { fail("UI_USAGE", "HTML replay requires --player") }
            if history == nil { history = 0.2 }
        }
        if let first = sizes.first {
            if play || output != nil { fail("UI_USAGE", "--sizes cannot be used with --play or --out") }
            (width, height) = first
        }
        if play && (!changes.isEmpty || output != nil) {
            fail("UI_USAGE", "--play cannot be combined with --set or --out")
        }
        if bridge != nil && (player || play) {
            fail("UI_USAGE", "Web players already include their own bridge")
        }
        for input in [file, script, bridge].compactMap({ $0 }) {
            if output?.standardizedFileURL == URL(fileURLWithPath: input).standardizedFileURL {
                fail("UI_USAGE", "--out must differ from the input files")
            }
        }
        inputPath = file
        scriptPath = script
        html = read(file)
        if player && (play || !html.contains("id=\"wasm\"") || !html.contains("id=\"editor\"")) {
            fail("UI_USAGE", "Use the .html player from wave web, or the .wave source for editor snapshots")
        }
        let playJS = URL(fileURLWithPath: pageJS).deletingLastPathComponent().appendingPathComponent("play.js")
        let parameter = timeline ? "WaveTest" : ""
        test = script.map { testFunction(read($0), path: $0, parameter: parameter) }
        func helper(_ name: String) -> String {
            read(playJS.deletingLastPathComponent().appendingPathComponent(name).path)
        }
        let layout = play ? nil : helper("layout.js")
        let labels = canvas ? helper("canvas.js") : nil
        let replay = history == nil ? nil : "if (window === top) {\n" + helper("replay.js") + "\n}"
        probe = [read(play ? playJS.path : pageJS), layout, labels, replay, bridge.map(read)]
            .compactMap { $0 }.joined(separator: "\n")
    }
}

// Accept both IIFEs/expressions and explicit return statements. Syntax-check
// without executing the test, so even a throwing gesture runs exactly once.
func testFunction(_ source: String, path: String, parameter: String) -> String {
    let expression = source.replacingOccurrences(of: #";\s*$"#, with: "", options: .regularExpression)
    let candidate = "async (\(parameter)) => (\n\(expression)\n)"
    let body = "async (\(parameter)) => {\n\(source)\n}"
    let context = JSContext()!
    var error: JSValueRef?
    for variant in [candidate, body] {
        let code = JSStringCreateWithCFString(variant as CFString)
        defer { JSStringRelease(code) }
        if JSCheckScriptSyntax(context.jsGlobalContextRef, code, nil, 1, &error) { return variant }
    }
    let exception = JSValue(jsValueRef: error, in: context)
    var diagnostic: JSON = ["code": "UI_SCRIPT", "file": path,
                            "message": exception?.toString() ?? "Invalid test script"]
    if let line = exception?.forProperty("line")?.toInt32(), line > 1 {
        // The closing brace may be where the parser detected an incomplete expression.
        let count = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).count
        diagnostic["line"] = min(Int(line) - 1, max(1, count))
    }
    if let col = exception?.forProperty("column")?.toInt32(), col > 0 { diagnostic["column"] = col }
    finish(["errors": [diagnostic]])
}

// WebKit suspends requestAnimationFrame for an occluded view. Report visibility
// to WebKit without ever ordering this window onto a screen or taking focus.
final class RenderWindow: NSWindow {
    override var isVisible: Bool { true }
    override var occlusionState: NSWindow.OcclusionState { [.visible] }
    // Give canvas and WebGL the same 2x backing as the final PNG, even on a
    // standard-density display. Changing only snapshotWidth leaves canvases at 1x.
    override var backingScaleFactor: CGFloat { 2 }
}

@MainActor final class Runner: NSObject, WKNavigationDelegate {
    let options: Options
    // A non-opaque origin lets WebKit supply the thrown message and line number.
    // Nothing is fetched from this synthetic URL.
    let origin = URL(string: "wave-editor://local/editor.html")!
    let window: RenderWindow
    let view: WKWebView
    var started = false
    var stage = "loading the editor"

    init(_ options: Options) {
        self.options = options
        let bounds = NSRect(x: 0, y: 0, width: options.width, height: options.height)
        window = RenderWindow(contentRect: bounds, styleMask: .borderless, backing: .buffered, defer: false)
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.mediaTypesRequiringUserActionForPlayback = .all
        config.userContentController.addUserScript(WKUserScript(
            source: options.probe, injectionTime: .atDocumentStart, forMainFrameOnly: !options.play && !options.player))
        if let test = options.test {
            // A separate script gives author code a stable one-line prefix in
            // every mode. Ask WebKit for its URL rather than assuming a script ID.
            let target = options.player ? "window !== top" : "window === top"
            let binding = "if (\(target)) { window.__waveUITest.timeline = \(options.timeline); window.__waveUITest.scriptURL = new Error().sourceURL; window.__waveUITest.script = \(test); }"
            config.userContentController.addUserScript(WKUserScript(
                source: binding, injectionTime: .atDocumentStart, forMainFrameOnly: !options.player))
        }
        view = WKWebView(frame: bounds, configuration: config)
        super.init()
        window.isReleasedWhenClosed = false
        window.contentView = view
        view.navigationDelegate = self
    }

    func start() {
        DispatchQueue.main.asyncAfter(deadline: .now() + options.timeout) { [self] in
            fail("UI_TIMEOUT", "Timed out after \(options.timeout) seconds while \(stage)")
        }
        // The page is self-contained. No directory is granted file read access.
        if options.play || options.player {
            // Keep the page's media suspended for the entire process lifetime.
            // Only an OfflineAudioContext in play.js renders, into a RAM buffer.
            stage = "disabling media playback"
            view.setAllMediaPlaybackSuspended(true) { [self] in
                stage = "loading the web player"
                view.loadHTMLString(options.html, baseURL: origin)
            }
        } else {
            view.loadHTMLString(options.html, baseURL: origin)
        }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void) {
        if (options.play || options.player) && action.targetFrame?.isMainFrame == false &&
            action.request.url?.absoluteString == "about:srcdoc" {
            decisionHandler(.allow)
            return
        }
        guard !started, action.targetFrame?.isMainFrame == true, action.request.url == origin else {
            decisionHandler(.cancel)
            fail("UI_NAVIGATION", "Only the input editor may navigate this view")
        }
        started = true
        decisionHandler(.allow)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        fail("UI_LOAD", error.localizedDescription)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        fail("UI_LOAD", error.localizedDescription)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        fail("UI_LOAD", "WebKit terminated the editor process")
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        Task { await run() }
    }

    func run() async {
        stage = options.play ? "rendering the offline audio graph" : "running the editor and test"
        do {
            let raw = try await view.callAsyncJavaScript(
                // Root the promise for WebKit even if a buggy test never resolves it.
                """
                const harness = window.__waveUITest;
                harness.pending = \(options.player ? "harness.player(changes, seconds || null, history)" : options.play ? "harness.run(changes, harness.script, exportWAV)" : "harness.run(changes, harness.script)");
                return await harness.pending;
                """,
                arguments: ["changes": options.changes, "exportWAV": options.exportWAV,
                            "seconds": options.replayTime ?? 0, "history": options.history ?? 0], contentWorld: .page)
            guard let string = raw as? String,
                  var report = try JSONSerialization.jsonObject(with: Data(string.utf8)) as? JSON,
                  let errors = report["errors"] as? [JSON] else {
                fail("UI_JSON", "The editor did not return a JSON report")
            }
            if !errors.isEmpty { reportFailure(errors) }
            if !options.play {
                // Resize the same document after its single replay and script.
                // Keep the named images outside the JSON result.
                let batch = !options.sizes.isEmpty
                let targets = batch ? options.sizes : [(options.width, options.height)]
                var rows = [JSON]()
                for (index, (w,h)) in targets.enumerated() {
                    stage = "checking layout at \(w)×\(h)"
                    if batch { window.setContentSize(NSSize(width: w, height: h)) }
                    let value = try await view.callAsyncJavaScript(
                        "return await window.__waveUITest.layout(width, height, player, resized)",
                        arguments: ["width": w, "height": h, "player": options.player,
                                    "resized": batch], contentWorld: .page)
                    guard var row = value as? JSON else { fail("UI_JSON", "Missing layout report") }
                    if let errors = row["errors"] as? [JSON], !errors.isEmpty { reportFailure(errors) }
                    if let dir = options.shots {
                        let name = String(format:"%02d-%dx%d.png", index+1, w, h)
                        _ = try await capture(dir.appendingPathComponent(name), width: w, height: h)
                        row["image"] = name
                    }
                    rows.append(row)
                }
                if batch {
                    report = report.filter { ["script", "audio_time_s", "audio_updates", "errors"].contains($0.key) }
                    report["layouts"] = rows
                } else {
                    report["layout"] = rows.first
                }
            }
            if let output = options.output {
                stage = "capturing the editor"
                report["screenshot"] = try await capture(output, width: options.width, height: options.height)
                report["output"] = output.path
            }
            finish(report)
        } catch {
            let ns = error as NSError
            let message = ns.userInfo["WKJavaScriptExceptionMessage"] as? String ?? ns.localizedDescription
            reportFailure([["code": "UI_SCRIPT", "message": message]])
        }
    }

    func reportFailure(_ errors: [JSON]) -> Never {
        let diagnostics = errors.map { error in
            var result = error
            // A failed console.assert constructs its Error inside the harness.
            // Only use a frame tagged with this particular test's WebKit URL.
            if let url = result.removeValue(forKey: "caller") as? String,
               let stack = error["stack"] as? String,
               let frame = stack.split(separator: "\n").first(where: { $0.contains("@\(url):") }) {
                let location = frame.split(separator: ":").suffix(2)
                if let line = location.first.flatMap({ Int($0) }), line > 1,
                   let column = location.last.flatMap({ Int($0) }) {
                    result["inTest"] = true
                    result["line"] = line - 1
                    result["column"] = column
                }
            }
            if result.removeValue(forKey: "inTest") as? Bool == true {
                result["file"] = options.scriptPath
            } else if error["file"] as? String == origin.absoluteString {
                result["file"] = options.inputPath
            } else if error["code"] as? String == "UI_SCRIPT" || error["file"] as? String == "undefined" {
                result["file"] = options.scriptPath
            }
            return result
        }
        finish(["errors": diagnostics])
    }

    func capture(_ output: URL, width: Int, height: Int) async throws -> JSON {
        let config = WKSnapshotConfiguration()
        config.rect = view.bounds
        // Snapshot size is measured in points against a 2x backing store.
        // Keep layout, viewport, WebGL rendering and script coordinates intact.
        let half = options.scale == 1 && width % 2 == 0 && height % 2 == 0
        if half { config.snapshotWidth = NSNumber(value: width / 2) }
        config.afterScreenUpdates = true
        let image: NSImage
        do { image = try await view.takeSnapshot(configuration: config) }
        catch { fail("UI_SNAPSHOT", error.localizedDescription) }
        guard let source = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
            fail("UI_SNAPSHOT", "WebKit returned no bitmap")
        }
        let w = width * options.scale, h = height * options.scale
        let pixels: CGImage
        if source.width == w && source.height == h {
            pixels = source
        } else if options.scale == 1 && source.width == 2 * w && source.height == 2 * h {
            // An odd viewport cannot be expressed as integer half-points.
            guard let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8,
                   bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                   bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
                fail("UI_SNAPSHOT", "Cannot allocate the 1x bitmap")
            }
            context.interpolationQuality = .high
            context.draw(source, in: CGRect(x: 0, y: 0, width: w, height: h))
            guard let scaled = context.makeImage() else { fail("UI_SNAPSHOT", "Cannot produce a 1x PNG") }
            pixels = scaled
        } else {
            fail("UI_SNAPSHOT", "WebKit returned \(source.width) × \(source.height), expected \(w) × \(h)")
        }
        let bitmap = NSBitmapImageRep(cgImage: pixels)
        bitmap.size = view.bounds.size
        guard let data = bitmap.representation(using: .png, properties: [:]) else {
            fail("UI_SNAPSHOT", "PNG encoding failed")
        }
        // A frame callback can throw while the snapshot is being taken.
        let errors = try await view.evaluateJavaScript(options.player
            ? "window.__waveUITest.errors.concat(...['editor','transport'].map(id => document.getElementById(id)?.contentWindow?.__waveUITest?.errors || []))"
            : "window.__waveUITest.errors")
        if let failures = errors as? [JSON], !failures.isEmpty { reportFailure(failures) }
        do {
            try FileManager.default.createDirectory(at: output.deletingLastPathComponent(), withIntermediateDirectories: true)
            try data.write(to: output, options: .atomic)
        } catch { fail("UI_IO", "\(output.path) — \(error.localizedDescription)") }
        return ["path": output.path, "width": pixels.width, "height": pixels.height, "scale": options.scale]
    }
}

@main enum Main {
    @MainActor static func main() {
        let options = Options()
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let runner = Runner(options)
        DispatchQueue.main.async { runner.start() }
        app.run()
    }
}
