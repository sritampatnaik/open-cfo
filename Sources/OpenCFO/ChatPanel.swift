import OpenCFOStorage
import SwiftUI

@MainActor
struct ChatPanel: View {
    let library: Library
    let close: () -> Void
    @Environment(\.openSettings) private var openSettings
    @FocusState private var composing: Bool

    private var chat: ChatSession { library.chat }

    var body: some View {
        let model = library.chatModel
        VStack(spacing: 0) {
            header
            Color.rule.frame(height: 1)
            if chat.messages.isEmpty {
                ScrollView {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("How can I help?").font(.system(size: 22, weight: .medium)).tracking(-0.5)
                        Text("Explore your finances or change categories. You’ll review each edit before it’s saved.")
                            .foregroundStyle(Color.muted).lineSpacing(2).padding(.bottom, 10)
                        suggestion("Spending by category this year", icon: "chart.pie", model: model)
                        suggestion("Search statements for ride sharing", icon: "doc.text.magnifyingglass", model: model)
                        if model.provider != nil {
                            suggestion("Compare spending and check for duplicates", icon: "doc.on.doc", model: model)
                        }
                        suggestion("What's my net worth?", icon: "chart.line.uptrend.xyaxis", model: model)
                        suggestion("Categorize GRAB as Travel", icon: "tag", model: model)
                    }
                    .padding(.horizontal, 20).padding(.vertical, 32)
                }
            } else {
                transcript
            }
            composer(model)
        }
        .background(Color.sidebar)
        .overlay(alignment: .leading) { Color.rule.frame(width: 1) }
        .defaultFocus($composing, true)
        .task {
            // The sidebar search field can still be resigning first responder
            // during the presentation transaction.
            await Task.yield()
            if !Task.isCancelled { composing = true }
        }
        .onChange(of: chat.applying) { _, applying in
            if !applying { composing = true }
        }
    }

    private var header: some View {
        HStack(spacing: 10) {
            Image(systemName: "sparkles")
                .font(.system(size: 17, weight: .medium)).foregroundStyle(Color.action)
                .frame(width: 36, height: 36).background(Color.action.opacity(0.1), in: Circle())
            VStack(alignment: .leading, spacing: 3) {
                Text("Ask CFO").font(.system(size: 17, weight: .medium)).tracking(-0.3)
                Text(library.month.map { "\(monthLabel($0)) · \(library.currency)" } ?? "Your workspace")
                    .font(.callout).foregroundStyle(Color.muted).lineLimit(1).minimumScaleFactor(0.8)
            }
            Spacer(minLength: 0)
            Button("Clear chat", systemImage: "trash") {
                chat.clear()
                composing = true
            }
            .disabled(chat.applying || (chat.messages.isEmpty && chat.draft.isEmpty))
            .help("Clear chat")
            Button("Close Ask CFO", systemImage: "xmark", action: close).help("Close Ask CFO")
        }
        .labelStyle(.iconOnly).buttonStyle(CapsuleAction(iconOnly: true))
        .padding(.horizontal, 18).frame(height: 84).background(WindowDragRegion())
    }

    private func suggestion(_ text: String, icon: String, model: ChatModel) -> some View {
        Button {
            chat.send(text, using: model, in: library)
            composing = true
        } label: {
            HStack(spacing: 10) {
                Image(systemName: icon).frame(width: 16).foregroundStyle(Color.action)
                Text(text).fontWeight(.medium).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                Image(systemName: "arrow.up.right").font(.caption).foregroundStyle(Color.muted)
            }
            .padding(13).paperCard().contentShape(Rectangle())
        }
        .buttonStyle(.plain).disabled(chat.applying)
    }

    private var transcript: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    ForEach(chat.messages) { message in
                        turn(message)
                    }
                    if chat.waiting || chat.applying {
                        HStack {
                            ProgressView().controlSize(.small)
                            Text(chat.applying ? "Applying changes…" : chat.steps.last ?? "Opening ledger…")
                                .font(.callout).foregroundStyle(Color.muted)
                        }
                    }
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(.horizontal, 18).padding(.top, 18)
            }
            .onChange(of: chat.messages.last?.id, initial: true) {
                proxy.scrollTo("end", anchor: .bottom)
            }
        }
    }

    @ViewBuilder private func turn(_ message: ChatSession.Message) -> some View {
        switch message.kind {
        case .question:
            Text(verbatim: message.text)
                .textSelection(.enabled).lineSpacing(2).padding(12)
                .background(Color.action.opacity(0.1), in: RoundedRectangle(cornerRadius: 14))
                .padding(.leading, 24).frame(maxWidth: .infinity, alignment: .trailing)
        case .notice, .failure:
            Label {
                Text(verbatim: message.text).textSelection(.enabled)
            } icon: {
                Image(systemName: message.kind == .failure ? "exclamationmark.circle" : "info.circle")
            }
            .font(.callout).foregroundStyle(message.kind == .failure ? Color.outgoing : .muted)
        case .answer, .preview:
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Label(message.kind == .preview ? "Proposed changes" : "Ask CFO",
                          systemImage: message.kind == .preview ? "square.and.pencil" : "sparkles")
                        .font(.callout.weight(.semibold)).foregroundStyle(Color.action)
                    if message.lines.count > 3 {
                        Spacer()
                        Label("\(message.lines.count) rows", systemImage: "arrow.up.arrow.down")
                            .font(.caption).foregroundStyle(Color.muted)
                    }
                }
                Text(verbatim: message.text).lineSpacing(2).textSelection(.enabled)
                if !message.steps.isEmpty {
                    DisclosureGroup(message.steps.count == 1 ? "1 step" : "\(message.steps.count) steps") {
                        ForEach(message.steps.indices, id: \.self) { index in
                            let title = message.steps[index].trimmingCharacters(in: CharacterSet(charactersIn: "…"))
                            Text("\(index + 1). \(title)").frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .font(.caption).foregroundStyle(Color.muted)
                }
                if !message.lines.isEmpty {
                    breakdown(message.lines)
                }
                if chat.canApply, chat.messages.last?.id == message.id {
                    HStack {
                        Spacer()
                        Button("Cancel") {
                            chat.cancel(message.id)
                            composing = true
                        }.buttonStyle(CapsuleAction())
                        Button("Apply") { chat.apply(message.id, in: library) }
                            .buttonStyle(CapsuleAction(prominent: true))
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading).padding(14).paperCard()
        }
    }

    @ViewBuilder private func breakdown(_ lines: [String]) -> some View {
        let rows = ForEach(lines.indices, id: \.self) { index in
            VStack(alignment: .leading, spacing: 7) {
                Color.rule.frame(height: 1)
                Text(verbatim: lines[index]).font(.callout.monospacedDigit()).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        if lines.count <= 3 {
            rows
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 7) { rows }.padding(.trailing, 8)
            }
            .frame(height: min(176, CGFloat(lines.count) * 30))
            .scrollIndicators(.visible)
        }
    }

    private func composer(_ model: ChatModel) -> some View {
        @Bindable var chat = chat
        let enabled = !chat.waiting && !chat.applying && !chat.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        func send() {
            chat.send(chat.draft, using: model, in: library)
            composing = true
        }
        return VStack(alignment: .leading, spacing: 9) {
            Button {
                library.settingsTab = .ai
                openSettings()
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: model.provider == .openai ? "cloud" : "lock")
                    Text(library.chatStatus).lineLimit(1).truncationMode(.middle)
                    Image(systemName: "chevron.down").font(.caption2)
                }
                .font(.callout.weight(.medium)).foregroundStyle(Color.muted)
            }.buttonStyle(.plain).help("Chat model · AI Settings")
            HStack(alignment: .bottom, spacing: 8) {
                TextField("Ask a question or request an edit…", text: $chat.draft, axis: .vertical)
                    .textFieldStyle(.plain).lineLimit(1...4).focused($composing)
                    .onSubmit(send)
                    .onKeyPress(keys: [.return], phases: .down) { key in
                        guard key.modifiers.isEmpty else { return .ignored }
                        send()
                        return .handled
                    }
                    .padding(.vertical, 8)
                Button("Send", systemImage: "arrow.up", action: send)
                    .labelStyle(.iconOnly).buttonStyle(CapsuleAction(iconOnly: true, prominent: true))
                    .disabled(!enabled).help("Send (Return)")
            }
            .padding(.leading, 14).padding(.trailing, 9).padding(.vertical, 10)
            .paperCard().overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(
                composing ? Color.action.opacity(0.65) : .clear))
            Text(model.disclosure)
                .font(.caption).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 18).padding(.top, 12).padding(.bottom, 16)
    }
}
