import AppKit
import SwiftUI

@main
@MainActor
struct OpenCFOApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var library = Library()

    var body: some Scene {
        Window("Open CFO", id: "workspace") {
            WorkspaceView(library: library)
                .frame(minWidth: 840, minHeight: 500)
                .disabled(library.brokerBusy)
                .preventClose(library.brokerBusy)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1220, height: 740)
        .windowResizability(.contentMinSize)

        Settings {
            AppSettings(library: library)
        }
    }
}

@MainActor
private final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationWillFinishLaunching(_ notification: Notification) {
        // SwiftPM launches a bare executable rather than an application bundle.
        NSApp.setActivationPolicy(.regular)
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}
