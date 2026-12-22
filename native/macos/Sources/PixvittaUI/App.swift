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
    let commands: Commands
    private(set) var window: MainWindow?

    override init() {
        let manager = FileManager.default
        func directory(_ place: FileManager.SearchPathDirectory) -> URL {
            manager.urls(for: place, in: .userDomainMask)[0].appending(path: "Pixvitta Native", directoryHint: .isDirectory)
        }
        viewer = Viewer(configDirectory: directory(.applicationSupportDirectory),
                        thumbnailDirectory: directory(.cachesDirectory).appending(path: "thumbnails"))
        commands = Commands(viewer: viewer, player: player)
        super.init()
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        // Photos are looked at against the dark, whatever the system's look.
        NSApp.appearance = NSAppearance(named: .darkAqua)
        NSApp.mainMenu = commands.mainMenu()
        let window = MainWindow(viewer: viewer, player: player, commands: commands)
        commands.window = window
        self.window = window
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate()
        // As `Pixvitta <path>` from a terminal.
        if let path = CommandLine.arguments.dropFirst().first(where: { !$0.hasPrefix("-") }), viewer.collection == nil {
            viewer.open(URL(fileURLWithPath: path))
        }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        if let url = urls.first(where: \.isFileURL) { viewer.open(url) }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) {
        viewer.save()
        player.shutDown()
    }
}
