import OpenCFOStorage
import SwiftUI

struct OpenAISettings: View {
    let library: Library
    @Binding var busy: Bool
    @FocusState.Binding var keyFocused: Bool
    @State private var key = ""
    @State private var error: String?
    @State private var confirmRemoval = false
    @State private var confirmSharing = false
    @State private var resuming = false

    private var enabled: Bool { library.openAIMode == .enabled }
    private var configured: Bool { library.openAIMode != .off }
    private var savedChat: ChatModel { library.aiSettings?.chatModel(mode: .enabled) ?? .local }

    private var disclosure: String {
        let imports = library.aiSettings?.activeProvider(mode: .enabled) == .openai
        guard imports || savedChat.provider == .openai else {
            return "No saved tasks use OpenAI. This key stays unused until you save an OpenAI model."
        }
        return [
            "Key changes apply immediately to saved OpenAI tasks. Pausing switches those tasks to built-in tools.",
            imports ? "Imports may send date labels, masked statement text and matching rules." : nil,
            savedChat.provider == .openai ? "Chat: \(savedChat.disclosure)" : nil,
            "API charges apply."
        ].compactMap { $0 }.joined(separator: " ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("OpenAI API key").font(.headline)
                Spacer()
                Label(enabled ? "Enabled" : configured ? "Paused" : "No key", systemImage: "key")
                    .font(.callout).foregroundStyle(Color.muted)
            }
            Text(disclosure).font(.callout).foregroundStyle(Color.muted)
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
                    Button(enabled ? "Pause" : "Resume") {
                        if enabled { update(.pause) } else { enable(resume: true) }
                    }.buttonStyle(CapsuleAction())
                }
                Button(configured ? "Replace & enable" : "Save & enable") { enable(resume: false) }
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
        .alert("Enable OpenAI with summary sharing?", isPresented: $confirmSharing) {
            Button("Cancel", role: .cancel) {}
            Button("Enable & allow sharing") { update(resuming ? .resume : .save(key)) }
        } message: {
            Text("Your saved chat settings allow Ask CFO to send your question and calculated summaries. \(ChatModel.summaryDisclosure)")
        }
    }

    private func enable(resume: Bool) {
        if !enabled && savedChat.shareSummaries {
            resuming = resume
            confirmSharing = true
        } else {
            update(resume ? .resume : .save(key))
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
