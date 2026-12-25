import AppKit

/// The app, for its main file to run.
@MainActor
public enum PixvittaApp {
    public static func run() {
        // What libmpv needs to read numbers.
        setlocale(LC_NUMERIC, "C")
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let viewer: Viewer
    let player = Player()
    let updates = Updates()
    let commands: Commands
    private(set) var window: MainWindow?

    override init() {
        let manager = FileManager.default
        func directory(_ place: FileManager.SearchPathDirectory, _ name: String) -> URL {
            manager.urls(for: place, in: .userDomainMask)[0].appending(path: name, directoryHint: .isDirectory)
        }
        let support = manager.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        viewer = Viewer(configDirectory: directory(.applicationSupportDirectory, Build.dataName),
                        thumbnailCache: directory(.cachesDirectory, Build.dataName).appending(path: "thumbnails"),
                        webCache: directory(.cachesDirectory, Build.webName).appending(path: "web"),
                        webLock: support.appending(path: Build.webLockName),
                        electronDirectory: directory(.applicationSupportDirectory, Build.name))
        commands = Commands(viewer: viewer, player: player, updates: updates)
        super.init()
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        // Photos are looked at against the dark, whatever the system's look.
        NSApp.appearance = NSAppearance(named: .darkAqua)
        NSApp.mainMenu = commands.mainMenu()
        let window = MainWindow(viewer: viewer, player: player, commands: commands, updates: updates)
        commands.window = window
        viewer.askToReplace = { [commands] in commands.askToReplace(mix: $0, count: $1, saved: $2, go: $3) }
        self.window = window
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate()
        autoupdate(self) { $0.tellRateLimit() }
        updates.start()
        // As `Pixvitta <paths or an address>` from a terminal.
        let places = CommandLine.arguments.dropFirst().filter { !$0.hasPrefix("-") }
        if let first = places.first, viewer.collection == nil {
            if first.contains("://") { viewer.openAddress(first) } else { viewer.open(places.map { URL(fileURLWithPath: $0) }) }
        }
    }

    /// Once a site has refused a request for coming too soon, all that is
    /// left is to quit.
    private func tellRateLimit() {
        guard viewer.rateLimited else { return }
        // Not while the viewer is still changing.
        DispatchQueue.main.async {
            let alert = NSAlert()
            alert.alertStyle = .critical
            alert.messageText = "Request limit reached"
            alert.informativeText = "Pixvitta was rate-limited by a media provider and must quit to stop further requests."
            alert.addButton(withTitle: "Quit Pixvitta")
            alert.runModal()
            NSApp.terminate(nil)
        }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        viewer.open(urls.filter(\.isFileURL))
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) {
        viewer.shutDown()
        player.shutDown()
    }
}
