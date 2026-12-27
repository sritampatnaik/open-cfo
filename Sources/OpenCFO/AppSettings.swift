import OpenCFOStorage
import SwiftUI

enum SettingsTab: String, CaseIterable {
    case ai = "AI Settings"
    case brokerages = "Brokerages"
}

struct AppSettings: View {
    @Bindable var library: Library
    @State private var updatingAI = false
    @State private var draft: AISettings?
    @FocusState private var focusedTab: SettingsTab?

    var body: some View {
        let busy = updatingAI || library.brokerBusy
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                ForEach(SettingsTab.allCases, id: \.self) { tab in
                    let selected = library.settingsTab == tab
                    Button { library.settingsTab = tab } label: {
                        Label(tab.rawValue, systemImage: tab == .ai ? "sparkles" : "building.columns")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(selected ? Color.action : Color.muted)
                            .frame(maxWidth: .infinity, minHeight: 32)
                            .background(selected ? Color.surface : Color.clear, in: RoundedRectangle(cornerRadius: 8))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .focused($focusedTab, equals: tab)
                    .focusEffectDisabled()
                    .overlay {
                        if focusedTab == tab {
                            RoundedRectangle(cornerRadius: 8).stroke(Color.action.opacity(0.45))
                                .allowsHitTesting(false)
                        }
                    }
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .padding(4).background(Color.highlight, in: RoundedRectangle(cornerRadius: 11))
            .padding(.horizontal, 26).padding(.top, 18).disabled(busy)
            Group {
                switch library.settingsTab {
                case .ai:
                    if library.ready, let draft = Binding($draft), let models = library.aiModels {
                        AISettingsPane(library: library, models: models, draft: draft, busy: $updatingAI)
                    } else {
                        ProgressView().controlSize(.small)
                    }
                case .brokerages: BrokerageSettings(library: library)
                }
            }
            .frame(height: 520)
        }
        .frame(width: 592)
        .onChange(of: library.aiSettings, initial: true) { _, saved in draft = saved }
        .onDisappear { draft = library.aiSettings }
        .onChange(of: library.settingsTab) { _, selected in focusedTab = selected }
        .background(Color.sidebar).foregroundStyle(Color.ink).tint(Color.action)
        .preventClose(busy)
    }
}

extension View {
    @ViewBuilder func preventClose(_ busy: Bool) -> some View {
        if #available(macOS 15, *) {
            windowDismissBehavior(busy ? .disabled : .automatic)
        } else {
            background { if busy { WindowCloseLock() } }
        }
    }
}

// macOS 14 has no windowDismissBehavior. Disable both the close button and ⌘W.
private struct WindowCloseLock: NSViewRepresentable {
    final class LockView: NSView {
        private var restore = false

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            if restore { window?.styleMask.insert(.closable) }
            restore = newWindow?.styleMask.contains(.closable) == true
            if restore { newWindow?.styleMask.remove(.closable) }
            super.viewWillMove(toWindow: newWindow)
        }
    }

    func makeNSView(context: Context) -> NSView { LockView() }
    func updateNSView(_ view: NSView, context: Context) {}
}
