import OpenCFOStorage
import SwiftUI

struct OpenAISettings: View {
    let library: Library
    @State private var key = ""
    @State private var busy = false
    @State private var error: String?
    @State private var confirmRemoval = false
    @FocusState private var keyFocused: Bool

    private var enabled: Bool { library.openAIMode == .enabled }
    private var configured: Bool { library.openAIMode != .off }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack {
                LedgerMark().frame(width: 24, height: 24)
                Text("OpenAI imports").font(.system(size: 22, weight: .medium))
                Spacer()
                Text(enabled ? "Automatic" : configured ? "Paused" : "Off")
                    .foregroundStyle(enabled ? Color.incoming : Color.muted)
                    .padding(.horizontal, 10).padding(.vertical, 5)
                    .background(Color.highlight, in: Capsule())
            }
            Text("When enabled, each new PDF import automatically sends masked statement text to OpenAI for extraction and categorization. You won’t be asked again.")
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("OpenAI API key").font(.headline)
                    Spacer()
                    Link("Get a key ↗", destination: URL(string: "https://platform.openai.com/api-keys")!)
                }
                SecureField(configured ? "Enter a replacement key" : "sk-…", text: $key)
                    .textFieldStyle(.roundedBorder).accessibilityLabel("OpenAI API key")
                    .focused($keyFocused)
                Label(configured ? "Key saved in macOS Keychain" : "Stored securely in macOS Keychain",
                      systemImage: "lock").foregroundStyle(.secondary).font(.callout)
                if let error { Text(error).foregroundStyle(Color.outgoing) }
                HStack {
                    if configured {
                        Button("Remove key…") { confirmRemoval = true }.buttonStyle(.plain)
                            .foregroundStyle(Color.outgoing)
                    }
                    Spacer()
                    if busy { ProgressView().controlSize(.small) }
                    if configured {
                        Button(enabled ? "Pause" : "Resume") { update(enabled ? .pause : .resume) }
                            .buttonStyle(CapsuleAction())
                    }
                    Button(configured ? "Replace & enable" : "Save & enable") { update(.save(key)) }
                        .buttonStyle(CapsuleAction(prominent: true, disabledOpacity: 0.68))
                        .disabled(key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .padding(18).paperCard().disabled(busy || !library.ready)
            Text("OpenAI may receive dates, amounts, balances and merchant names. Masking can miss personal details. API charges apply. Original PDFs stay on this Mac.")
                .font(.callout).foregroundStyle(.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(26).padding(.bottom, 6).frame(width: 510)
        .background(Color.sidebar).foregroundStyle(Color.ink).tint(Color.action)
        .defaultFocus($keyFocused, true)
        .onDisappear { key = ""; error = nil }
        .alert("Remove the OpenAI key from this Mac?", isPresented: $confirmRemoval) {
            Button("Cancel", role: .cancel) {}
            Button("Remove key", role: .destructive) { update(.remove) }
        } message: {
            Text("Future imports will run offline. This won’t revoke your key at OpenAI.")
        }
    }

    private func update(_ change: OpenAIChange) {
        guard !busy else { return }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await library.configureOpenAI(change)
                key = ""
            } catch { self.error = error.localizedDescription }
        }
    }
}
