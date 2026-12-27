import OpenCFOStorage
import SwiftUI

struct OpenAISettings: View {
    let library: Library
    @Binding var busy: Bool
    @FocusState.Binding var keyFocused: Bool
    @State private var key = ""
    @State private var error: String?
    @State private var confirmRemoval = false

    private var enabled: Bool { library.openAIMode == .enabled }
    private var configured: Bool { library.openAIMode != .off }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("OpenAI API key").font(.headline)
                Spacer()
                Label(enabled ? "Enabled" : configured ? "Paused" : "No key", systemImage: "key")
                    .font(.callout).foregroundStyle(Color.muted)
            }
            Text(library.aiSettings?.provider == .ollama
                 ? "Ollama is the saved provider. This key stays unused until you save OpenAI as your provider."
                 : "Key changes apply immediately to saved OpenAI tasks. Imports may send masked statement text and matching rules. Chat sends only your new prompt. Pausing switches both to built-in tools.")
                .font(.callout).foregroundStyle(Color.muted)
            SecureField(configured ? "Enter a replacement key" : "sk-…", text: $key)
                .focused($keyFocused).textFieldStyle(.roundedBorder).accessibilityLabel("OpenAI API key")
            HStack {
                Label(configured ? "Key saved in macOS Keychain" : "Stored securely in macOS Keychain",
                      systemImage: "lock").foregroundStyle(.secondary).font(.callout)
                Spacer()
                Link("Get a key ↗", destination: URL(string: "https://platform.openai.com/api-keys")!)
            }
            if let error { Text(error).foregroundStyle(Color.outgoing) }
            HStack {
                if configured {
                    Button("Remove key…") { confirmRemoval = true }.buttonStyle(.plain)
                        .foregroundStyle(Color.outgoing)
                }
                Spacer()
                if configured {
                    Button(enabled ? "Pause" : "Resume") { update(enabled ? .pause : .resume) }
                        .buttonStyle(CapsuleAction())
                }
                Button(configured ? "Replace & enable" : "Save & enable") { update(.save(key)) }
                    .buttonStyle(CapsuleAction(prominent: true, disabledOpacity: 0.68))
                    .disabled(key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(14).paperCard()
        .onDisappear { key = ""; error = nil }
        .alert("Remove the OpenAI key from this Mac?", isPresented: $confirmRemoval) {
            Button("Cancel", role: .cancel) {}
            Button("Remove key", role: .destructive) { update(.remove) }
        } message: {
            Text("Imports and chat won’t use OpenAI. This won’t revoke your key at OpenAI or change Ollama settings.")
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
