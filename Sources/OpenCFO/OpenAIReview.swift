import OpenCFOStorage
import SwiftUI

struct OpenAIReview: View {
    let original: Statement
    @Binding var preview: String
    @Binding var apiKey: String
    let document: () async throws -> Data
    let apply: (Statement) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var approved = false
    @State private var sending = false
    @State private var error: String?
    @State private var proposal: Statement?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let draft = Binding($proposal) {
                let other = draft.wrappedValue.entries.filter { $0.category == .other }.count
                HStack {
                    Text("OpenAI draft · \(draft.wrappedValue.entries.count) rows vs. \(original.entries.count) before")
                        .font(.title2)
                    Spacer()
                    if other > 0 {
                        Text("Review Other (\(other))").foregroundStyle(.orange)
                            .help("Includes uncertain or unclassified transactions.")
                    }
                }
                StatementEditor(statement: draft, warnings: [
                    "Check for missing rows, wrong signs and transfers. Using this draft replaces your current edits for this PDF."
                ], document: document)
            } else {
                consent.disabled(sending)
                if let error { Text(error).foregroundStyle(Color.outgoing) }
            }
            Divider()
            HStack {
                Button(proposal == nil ? "Cancel" : "Keep original draft") { dismiss() }
                    .buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
                    .disabled(sending)
                Spacer()
                if sending {
                    ProgressView().controlSize(.small)
                    Text("Extracting and categorizing…")
                } else if let proposal {
                    Button("Use this draft") {
                        apply(proposal)
                        dismiss()
                    }.buttonStyle(CapsuleAction(prominent: true))
                } else {
                    Button("Send to OpenAI") {
                        sending = true
                        approved = false
                        error = nil
                        Task { await analyze() }
                    }
                    .buttonStyle(CapsuleAction(prominent: true))
                    .disabled(!approved || apiKey.isEmpty || preview.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .padding(22)
        .frame(minWidth: 720, idealWidth: 790, minHeight: 500, idealHeight: 570)
        .background(Color.paper)
        .interactiveDismissDisabled(sending)
    }

    private var consent: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Review what you send").font(.title2)
            Text(original.filename).lineLimit(1).truncationMode(.middle).foregroundStyle(.secondary)
            Text("GPT‑6.2 Sol extracts transactions from the text below. OpenAI Decisions (GPT‑6 Luna) categorizes the descriptions. The PDF stays on this Mac. OpenAI API charges apply.")
            Text("Masking can miss names and account details. Remove anything private before sending.")
                .foregroundStyle(.secondary)
            TextEditor(text: $preview)
                .font(.system(.body, design: .monospaced))
                .autocorrectionDisabled()
                .padding(8).paperCard()
                .accessibilityLabel("Statement text to send")
                .onChange(of: preview) { _, _ in approved = false }
            HStack {
                SecureField("OpenAI API key", text: $apiKey)
                Text("Kept only for this import batch.").foregroundStyle(.secondary)
            }
            Toggle("I reviewed this text and approve sending it to OpenAI.", isOn: $approved)
                .toggleStyle(.checkbox)
        }
    }

    private func analyze() async {
        defer { sending = false }
        do {
            var draft = original
            draft.entries = try await StatementParser.analyze(approvedText: preview, apiKey: apiKey)
            proposal = draft
        } catch { self.error = error.localizedDescription }
    }
}
