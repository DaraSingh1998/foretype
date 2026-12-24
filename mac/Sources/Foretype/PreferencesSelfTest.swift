import AppKit

/// `Foretype --settings-selftest [DIR]`: builds the Settings window around a stand-in host
/// (the real settings are read, never written) and checks it on made-up screens, never
/// showing it: every pane fits a 13-inch MacBook Air without scrolling (Apps and Model grow
/// with their rows and may scroll), a pane taller than the screen scrolls inside a window
/// that stays clear of the menu bar and the Dock, on a display above the main one too, and
/// the toolbar shows every tab. The Context pane is checked in each state of "Use text from
/// other apps", Personalization with website notes, and the setup and Custom Instructions
/// windows must fit too. The model recommendation is checked for made-up memory sizes and
/// languages, in Settings and in setup. With DIR, writes each pane as
/// DIR/<n>-<pane>-light.png and -dark.png (and setup.png). Run the bundled binary with
/// `-AppleLanguages '(hi)'` to check Hindi.
enum PreferencesSelfTest {
    /// Visible frames (below the menu bar, above a 48 pt Dock) in Cocoa coordinates.
    static let air13 = NSRect(x: 0, y: 72, width: 1470, height: 956 - 37 - 72)
    static let pro14 = NSRect(x: 0, y: 72, width: 1512, height: 982 - 38 - 72)
    /// A 1080p display above the 14-inch one: its own menu bar, no Dock.
    static let above = NSRect(x: -204, y: 982, width: 1920, height: 1080 - 25)
    static let tiny = NSRect(x: 0, y: 0, width: 1024, height: 420)

    static func run(dir: String?) -> Bool {
        var failures = 0
        func check(_ ok: Bool, _ what: String) {
            if !ok { failures += 1; print("FAIL: \(what)") }
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        GeneralPane.showsUpdatesForTesting = true
        let host = StandInHost()
        let prefs = PreferencesWindowController(host: host)
        guard let window = prefs.window, let content = window.contentView else { return false }
        let tabs = prefs.tabs
        var screen = air13
        tabs.visibleFrame = { _ in screen }
        let chrome = window.frame.height - content.frame.height
        func inside(_ v: NSRect) -> Bool { v.insetBy(dx: -0.5, dy: -0.5).contains(window.frame) }

        // Each pane on a 13-inch MacBook Air.
        for (i, pane) in prefs.panes.enumerated() {
            tabs.selectedTabViewItemIndex = i
            tabs.fit(animated: false)
            let name = pane.title ?? "?"
            let grows = pane is AppsPane || pane is ModelPane
            print(String(format: "%@: %.0f pt of %.0f%@", name, pane.contentHeight, screen.height - chrome,
                         pane.scrolls ? " (scrolls)" : ""))
            check(inside(screen), "\(name): window \(window.frame) outside the Air's screen \(screen)")
            check(grows || !pane.scrolls, "\(name): scrolls on a 13-inch MacBook Air")
            check(abs(content.frame.height - min(pane.contentHeight, floor(screen.height - chrome))) < 1,
                  "\(name): content \(content.frame.height) high for rows of \(pane.contentHeight)")
        }

        // A short screen: tall panes scroll inside a window as tall as the screen.
        screen = tiny
        for (i, pane) in prefs.panes.enumerated() {
            tabs.selectedTabViewItemIndex = i
            tabs.fit(animated: false)
            let name = pane.title ?? "?"
            let tall = pane.contentHeight > screen.height - chrome
            check(inside(screen), "\(name): window \(window.frame) outside the short screen \(screen)")
            check(pane.scrolls == tall, "\(name): scrolls \(pane.scrolls), rows \(pane.contentHeight)")
            if tall {
                check(abs(window.frame.height - screen.height) < 1, "\(name): window \(window.frame.height) high on a \(screen.height) screen")
                let doc = pane.view as? NSScrollView
                check((doc?.documentView?.frame.height ?? 0) > (doc?.contentView.bounds.height ?? .infinity),
                      "\(name): the rows don't extend below the window")
            }
        }

        // Switching panes keeps the window's top edge where the screen has room.
        screen = pro14
        tabs.selectedTabViewItemIndex = 6
        tabs.fit(animated: false)
        window.setFrameTopLeftPoint(NSPoint(x: 300, y: screen.maxY - 40))
        let top = window.frame.maxY
        tabs.selectedTabViewItemIndex = 7
        check(abs(window.frame.maxY - top) < 1 && inside(screen), "switching tabs moved the top edge: \(window.frame)")

        // Hanging off the bottom of a display above the main one: moved back up onto it.
        screen = above
        window.setFrameOrigin(NSPoint(x: 400, y: above.minY - 200))
        tabs.selectedTabViewItemIndex = 0
        tabs.fit(animated: false)
        check(inside(above), "window \(window.frame) not moved onto the display above \(above)")
        window.setFrameOrigin(NSPoint(x: above.maxX - 100, y: above.maxY - 50))
        tabs.fit(animated: false)
        check(inside(above), "window \(window.frame) not moved back from the display's top right corner")

        // An app list is as tall as its rows, between its bounds.
        let list = AppList(minHeight: 44, maxHeight: 280)
        func listHeight(_ n: Int) -> CGFloat {
            list.setRows((0..<n).map { _ in AppList.row(bundle: "com.apple.TextEdit", state: "Off", removeTip: "%@") {} })
            return list.constraints.first { $0.firstAttribute == .height }?.constant ?? 0
        }
        let (one, three, many) = (listHeight(1), listHeight(3), listHeight(30))
        check(one >= 44 && one < three && three < 280 && many == 280, "app list heights \(one), \(three), \(many)")

        // The frame math alone: growing down past the Dock moves the window up, not the top edge off screen.
        let f = PreferencesTabController.frame(content: NSSize(width: 580, height: 500), chrome: NSSize(width: 0, height: 80),
                                               current: NSRect(x: 100, y: 100, width: 580, height: 300), visible: air13)
        check(f == NSRect(x: 100, y: air13.minY, width: 580, height: 580), "frame(): \(f)")

        // Every tab in the toolbar, none in its overflow menu: a window that is never seen.
        screen = air13
        tabs.selectedTabViewItemIndex = 0
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()
        window.toolbar?.validateVisibleItems()
        content.layoutSubtreeIfNeeded()
        let shown = window.toolbar?.visibleItems?.count ?? 0
        let all = window.toolbar?.items.count ?? 0
        window.orderOut(nil)
        print("toolbar: \(shown) of \(all) tabs shown in a \(Int(window.frame.width)) pt window")
        check(all == prefs.panes.count && shown == all, "toolbar shows \(shown) of \(all) tabs")

        if let dir {
            try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            for (i, pane) in prefs.panes.enumerated() {
                let name = (pane.title ?? "pane").replacingOccurrences(of: " ", with: "-")
                for dark in [false, true] {
                    let path = "\(dir)/\(i + 1)-\(name)-\(dark ? "dark" : "light").png"
                    check((try? pane.png(dark: dark)?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
                }
            }
            print("panes written to \(dir)")
        }

        // A locked writing history (key unreadable, or a key that opens none of the file) and
        // locked details: their notes and Try Again still fit.
        host.settings.historyLocked = true
        host.aboutYouLocked = true
        for mismatch in [false, true] {
            host.settings.historyKeyMismatch = mismatch
            let state = mismatch ? "locked, other key" : "locked"
            for (i, pane) in prefs.panes.enumerated() where pane is PersonalizationPane || (!mismatch && pane is AboutYouPane) {
                pane.refresh()
                tabs.selectedTabViewItemIndex = i
                tabs.fit(animated: false)
                let name = pane.title ?? "?"
                print(String(format: "%@ (%@): %.0f pt", name, state, pane.contentHeight))
                check(inside(screen) && !pane.scrolls, "\(name) (\(state)): scrolls on a 13-inch MacBook Air")
                if let dir {
                    let path = "\(dir)/\(i + 1)-\(name.replacingOccurrences(of: " ", with: "-"))-\(mismatch ? "locked-key" : "locked").png"
                    check((try? pane.png(dark: false)?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
                }
            }
        }
        host.settings.historyKeyMismatch = false
        host.settings.historyLocked = false
        host.aboutYouLocked = false

        // The Context pane in every state of "Use text from other apps" (its rows show and
        // hide): windows in memory, paused, off. Nothing read yet (the tallest) came first.
        let entry = ContextPool.Entry(key: "1:1", app: "TextEdit", bundleId: "com.apple.TextEdit", title: "notes.rtf", text: "Q3 budget", visible: true)
        for (state, sight) in [("in memory", ContextSight(state: .on, entries: [entry])), ("paused", ContextSight(state: .paused)),
                               ("off", ContextSight(state: .off))] {
            host.contextSight = sight
            guard let i = prefs.panes.firstIndex(where: { $0 is ContextPane }) else { break }
            prefs.panes[i].refresh()
            tabs.selectedTabViewItemIndex = i
            tabs.fit(animated: false)
            print(String(format: "Context (%@): %.0f pt", state, prefs.panes[i].contentHeight))
            check(inside(screen) && !prefs.panes[i].scrolls, "Context (\(state)): scrolls on a 13-inch MacBook Air")
        }
        // Under 12 GB its note shows too, with nothing read yet: the tallest it gets.
        ContextPool.smallMemoryForTesting = true
        host.contextSight = ContextSight(state: .on)
        if let i = prefs.panes.firstIndex(where: { $0 is ContextPane }) {
            prefs.panes[i].refresh()
            tabs.selectedTabViewItemIndex = i
            tabs.fit(animated: false)
            print(String(format: "Context (under 12 GB, nothing read yet): %.0f pt", prefs.panes[i].contentHeight))
            check(inside(screen) && !prefs.panes[i].scrolls, "Context (under 12 GB): scrolls on a 13-inch MacBook Air")
            if let dir {
                let path = "\(dir)/\(i + 1)-Context-under-12GB.png"
                check((try? prefs.panes[i].png(dark: false)?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
            }
        }
        ContextPool.smallMemoryForTesting = false

        // Website notes in Settings ▸ Personalization (shown, never saved): their list and its
        // note still fit.
        host.settings.siteInstructionsForTesting = [
            "mail.google.com": "Short replies; sign off with \u{201C}Best\u{201D}.", "*.google.com": "Plain words, no jargon.",
            "github.com": "Technical and precise; Markdown for code.",
        ]
        if let i = prefs.panes.firstIndex(where: { $0 is PersonalizationPane }) {
            prefs.panes[i].refresh()
            tabs.selectedTabViewItemIndex = i
            tabs.fit(animated: false)
            print(String(format: "Personalization (3 website notes): %.0f pt", prefs.panes[i].contentHeight))
            check(inside(screen) && !prefs.panes[i].scrolls, "Personalization (website notes): scrolls on a 13-inch MacBook Air")
            if let dir {
                let path = "\(dir)/\(i + 1)-Personalization-websites.png"
                check((try? prefs.panes[i].png(dark: false)?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
            }
        }
        host.settings.siteInstructionsForTesting = nil

        // The Custom Instructions window with all three notes (the website's with its popup:
        // the host or the whole domain), and on one website's note from Settings.
        let site = Site(host: "mail.google.com", domain: "google.com")
        check(Site.of(url: "https://www.Mail.Google.com:443/mail/u/0/#inbox") == site, "Site.of: \(String(describing: Site.of(url: "https://mail.google.com/")))")
        check(Site.of(url: "file:///Users/me/notes.html") == nil && Site.of(url: "") == nil, "Site.of: a page that isn't http(s)")
        check(site.keys == ["mail.google.com", "*.google.com"] && Site(host: "google.com", domain: "google.com").keys == ["google.com", "*.google.com"]
              && Site(host: "10.0.0.2", domain: "10.0.0.2").keys == ["10.0.0.2"], "Site.keys")
        check(Site.describe("*.google.com") == L("All of %@", "google.com") && Site.describe("mail.google.com") == "mail.google.com", "Site.describe")
        let windows = [
            ("instructions", InstructionsWindowController(global: DefaultInstructions.shared.global, appName: "Google Chrome",
                                                          appBundle: "com.google.Chrome", appText: "", sites: .page(site, texts: [:]))),
            ("instructions-website", InstructionsWindowController(global: nil, appName: nil, appBundle: nil, appText: "",
                                                                  sites: .key("*.google.com", text: "Plain words, no jargon."))),
        ]
        for (name, w) in windows {
            guard let win = w.window, let c = win.contentView else { continue }
            let h = w.contentHeight
            let frameChrome = win.frame.height - c.frame.height
            print(String(format: "%@ window: %.0f pt of %.0f (content %.0f)", name, h, air13.height - frameChrome, c.frame.height))
            check(h <= air13.height - frameChrome, "\(name) window \(h) pt doesn't fit a 13-inch MacBook Air")
            check(c.frame.height + 0.5 >= h, "\(name) window content \(c.frame.height) pt cuts off rows of \(h)")
            let wide = c.subviews.first.map { $0.fittingSize.width } ?? 0
            check(wide <= c.frame.width + 0.5, "\(name) window rows \(wide) pt wider than \(c.frame.width)")
            if let dir {
                for dark in [false, true] {
                    let path = "\(dir)/\(name)-\(dark ? "dark" : "light").png"
                    check((try? PreferencesPane.png(of: c, dark: dark)?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
                }
            }
        }

        // The setup window, with its optional mention of other apps' text.
        let setup = OnboardingWindowController(models: host.models, settings: host.settings)
        if let w = setup.window, let c = w.contentView {
            w.layoutIfNeeded()
            let h = c.fittingSize.height
            print(String(format: "Setup: %.0f pt of %.0f (window content %.0f)", h, air13.height - chrome, c.frame.height))
            check(h <= air13.height - chrome, "setup window \(h) pt doesn't fit a 13-inch MacBook Air")
            check(c.frame.height + 0.5 >= h, "setup window content \(c.frame.height) pt cuts off rows of \(h)")
            if let dir {
                c.setFrameSize(NSSize(width: c.frame.width, height: c.fittingSize.height))
                for dark in [false, true] {
                    let path = "\(dir)/setup-\(dark ? "dark" : "light").png"
                    check((try? PreferencesPane.png(of: c, dark: dark)?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
                }
            }
        }
        // The recommended model by memory and languages: what Settings and setup say about it,
        // and that both still fit. The fallback never follows the languages.
        check(WritingLanguages.merge(preferred: ["en-IN", "hi-IN"], inputSources: [["en", "acf"], [], ["hi", "asa"], ["en"]])
              == ["en-IN", "hi-IN", "en", "hi"], "WritingLanguages.merge")
        check(WritingLanguages.merge(preferred: ["en"], inputSources: [["", "acf", "hi"]]) == ["en"],
              "WritingLanguages.merge: Unicode Hex Input is not a Hindi keyboard")
        print("languages of this Mac: \(WritingLanguages.current().joined(separator: ", "))")
        let (gemma, qwen, small) = ("gemma-4-e2b-q4km", "qwen3-1.7b-base-q4km", "qwen3-0.6b-base-q8")
        let bestFor = L("Best for Hindi and Hinglish")
        let because = L("Best for Hindi and Hinglish \u{00B7} Hindi is among your languages or keyboards")
        for (name, ram, languages, expected, fallback, note) in [
            ("english-16GB", 16, ["en-IN"], qwen, qwen, bestFor), ("hindi-16GB", 16, ["en-IN", "hi-IN"], gemma, qwen, because),
            ("hinglish-keyboard-32GB", 32, ["en", "hi-Latn"], gemma, qwen, because), ("hindi-12GB", 12, ["hi-IN"], qwen, qwen, nil),
            ("hindi-8GB", 8, ["hi-IN"], small, small, nil),
        ] as [(String, Int, [String], String, String, String?)] {
            let models = ModelManager(ramGB: ram, languages: languages, restoresPaused: false)
            check(models.recommended?.id == expected, "\(name): recommends \(models.recommended?.id ?? "nothing"), not \(expected)")
            check(models.fallbackFile == models.catalog.first { $0.id == fallback }?.file, "\(name): fallback \(models.fallbackFile ?? "none")")
            host.models = models
            guard let i = prefs.panes.firstIndex(where: { $0 is ModelPane }) else { break }
            prefs.panes[i].refresh()
            tabs.selectedTabViewItemIndex = i
            tabs.fit(animated: false)
            let shown = labels(prefs.panes[i].view)
            check(shown.filter { $0.stringValue == L("recommended") }.count == 1, "\(name): not one model marked recommended")
            let notes = shown.filter { $0.stringValue.hasPrefix(bestFor) }
            check(notes.map(\.stringValue) == (note.map { [$0] } ?? []), "\(name): notes \(notes.map(\.stringValue))")
            for n in notes { check(n.frame.width + 0.5 >= n.fittingSize.width, "\(name): note cut off at \(n.frame.width) of \(n.fittingSize.width) pt") }
            check(inside(screen), "\(name): window \(window.frame) outside the Air's screen")

            let setup = OnboardingWindowController(models: models, settings: host.settings)
            guard let c = setup.window?.contentView else { continue }
            c.layoutSubtreeIfNeeded()
            let reason = models.recommended?.recommendationReason
            check((reason != nil) == (expected == gemma), "\(name): setup's reason \(reason ?? "none")")
            check(reason.map { r in labels(c).contains { $0.stringValue.hasSuffix("\n" + r) } } ?? true, "\(name): setup doesn't show its reason")
            let h = c.fittingSize.height
            print(String(format: "%@: %@, Model %.0f pt, setup %.0f pt", name, models.recommended?.name ?? "-", prefs.panes[i].contentHeight, h))
            check(h <= air13.height - chrome && c.frame.height + 0.5 >= h, "\(name): setup needs \(h) pt, has \(c.frame.height)")
            if let dir {
                c.setFrameSize(NSSize(width: c.frame.width, height: h))
                for (what, png) in [("model", prefs.panes[i].png(dark: false)), ("setup", PreferencesPane.png(of: c, dark: false))] {
                    let path = "\(dir)/\(what)-\(name).png"
                    check((try? png?.write(to: URL(fileURLWithPath: path))) != nil, "writing \(path)")
                }
            }
        }

        print(failures == 0 ? "settings self-test passed" : "settings self-test: \(failures) failed")
        return failures == 0
    }

    /// Every text label under `v` that isn't hidden.
    private static func labels(_ v: NSView) -> [NSTextField] {
        if v.isHidden { return [] }
        return ((v as? NSTextField).map { [$0] } ?? []) + v.subviews.flatMap(labels)
    }
}

/// The Settings window's host for the self-test: the real settings and models folder, read
/// only; in-memory statistics, pause and Keychain (the server API key is never read); does
/// nothing when a control asks.
private final class StandInHost: PreferencesHost {
    let settings: AppSettings = {
        let s = AppSettings()
        s.keychain = Keychain(backend: KeychainSelfTest.Memory())
        return s
    }()
    var models = ModelManager(restoresPaused: false)
    let stats = UsageStats(storage: .init(load: { nil }, save: { _ in }))
    let pause: PauseState
    private let suite = "dev.foretype.settings-selftest.\(ProcessInfo.processInfo.processIdentifier)"

    init() {
        pause = PauseState(defaults: UserDefaults(suiteName: suite) ?? .standard)
    }

    deinit { UserDefaults.standard.removePersistentDomain(forName: suite) }

    var engineStatus: String { "ready \u{2014} Qwen3-1.7B-Base.Q4_K_M.gguf" }
    var aboutYou: AboutYou { AboutYou() }
    var aboutYouLocked = false
    var updates: UpdateController? { nil }
    var pauseDescription: String? { nil }
    var powerState: PowerState {
        var p = PowerState()
        p.hasBattery = true
        return p
    }

    func settingsChanged() {}
    func setPersonalize(_ on: Bool) {}
    func retryHistory() {}
    func historyStats() -> (records: Int, words: Int)? { nil }
    func confirmDeleteHistory() {}
    func openInstructions() {}
    func editSiteInstructions(_ key: String) {}
    func openScreenRecordingSettings() {}
    func isModelInUse(_ path: String) -> Bool { false }
    func useModelFile(_ path: String) {}
    func download(_ m: ModelInfo) {}
    func confirmDeleteModel(_ path: String) {}
    func applyServer(backend: String, url: String, model: String, apiKey: String?) {}
    func importWriting() {}
    func addAppException() {}
    func setAboutYou(_ details: AboutYou) {}
    func confirmClearAboutYou() {}
    func retryAboutYou() {}
    func pauseSuggestions(until: Date?) {}
    func resumeSuggestions() {}
    func powerSettingsChanged() {}
    func setUseOtherApps(_ on: Bool) {}
    func addNeverReadApp() {}
    /// The Context pane's tallest state: on, nothing read yet (the self-test can change it).
    var contextSight = ContextSight(state: .on)
    func showContextViewer() {}
}
