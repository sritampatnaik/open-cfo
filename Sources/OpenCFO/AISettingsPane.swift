import OpenCFOStorage
import SwiftUI

struct AISettingsPane: View {
    let library: Library
    let models: AIModels
    @Binding var draft: AISettings
    @Binding var busy: Bool
    @FocusState private var keyFocused: Bool
    @State private var confirmOpenAI = false
    @State private var error: String?

    private var active: AIProvider? { library.aiSettings?.activeProvider(mode: library.openAIMode) }
    private var enablesImports: Bool { active != .openai && draft.activeProvider(mode: library.openAIMode) == .openai }
    private var enablesChat: Bool {
        library.chatModel.provider != .openai && draft.chatModel(mode: library.openAIMode).provider == .openai
    }

    private var status: String {
        switch active {
        case .ollama: return "Ollama · on this Mac"
        case .openai: return "OpenAI · active"
        case nil:
            if library.aiSettings?.provider == .openai {
                if library.openAIMode == .paused { return "Built-in · OpenAI paused" }
                if library.openAIMode == .off { return "Built-in · no OpenAI key" }
            }
            return "Built-in parser only"
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { scroll in
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        modelCard {
                            keyFocused = true
                            withAnimation { scroll.scrollTo("key", anchor: .bottom) }
                        }
                        CategoryContext(rules: $draft.rules)
                        if draft.provider == .openai || library.openAIMode != .off {
                            OpenAISettings(library: library, busy: $busy, keyFocused: $keyFocused).id("key")
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 26).padding(.vertical, 16)
                }
            }
            Divider()
            VStack(alignment: .leading, spacing: 6) {
                if let error { Text(error).font(.callout).foregroundStyle(Color.outgoing) }
                HStack {
                    VStack(alignment: .leading, spacing: 3) {
                        Label("Imports: \(status)", systemImage: active == nil ? "internaldrive" : "doc.text")
                            .foregroundStyle(active == nil ? Color.muted : .incoming)
                        Label("Chat: \(library.chatStatus)", systemImage: "sparkles")
                            .foregroundStyle(library.chatModel.provider == nil ? Color.muted : .incoming)
                    }
                    .font(.callout.weight(.medium)).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    if busy { ProgressView().controlSize(.small) }
                    if draft != library.aiSettings {
                        Button("Revert") { if let saved = library.aiSettings { draft = saved } }
                            .buttonStyle(CapsuleAction())
                    }
                    Button("Save") {
                        if enablesImports || enablesChat {
                            confirmOpenAI = true
                        } else {
                            save()
                        }
                    }
                    .buttonStyle(CapsuleAction(prominent: true))
                    .disabled(draft == library.aiSettings)
                    .keyboardShortcut("s")
                }
            }
            .padding(.horizontal, 26).padding(.vertical, 12)
        }
        .disabled(busy)
        .onChange(of: draft) { error = nil }
        .alert("Use your enabled OpenAI key?", isPresented: $confirmOpenAI) {
            Button("Cancel", role: .cancel) {}
            Button("Save & use OpenAI") { save() }
        } message: {
            Text([
                enablesImports ? "Future imports may send date labels, masked statement text and matching rules to OpenAI." : nil,
                enablesChat ? "Chat sends only your new prompt to OpenAI, never your ledger or chat history." : nil,
                "API charges apply."
            ].compactMap { $0 }.joined(separator: " "))
        }
    }

    private func modelCard(showKey: @escaping () -> Void) -> some View {
        let local = draft.provider == .ollama
        let choices = local ? models.ollama : models.openai
        let tasks = local ? $draft.ollama : $draft.openai
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Provider").font(.headline)
                if !local {
                    Button(library.openAIMode == .off ? "Add API key" : "Manage key", systemImage: "key", action: showKey)
                        .buttonStyle(.link).font(.callout)
                }
                Spacer()
                Picker("Provider", selection: $draft.provider) {
                    Text("OpenAI").tag(AIProvider.openai)
                    Text("Ollama").tag(AIProvider.ollama)
                }
                .labelsHidden().pickerStyle(.segmented).frame(width: 250)
            }
            Divider()
            TaskModelPicker(title: "Statement month", icon: "calendar", choices: choices.month,
                            custom: local, model: tasks.month)
            TaskModelPicker(title: "Transaction extraction", icon: "doc.text", choices: choices.extraction,
                            custom: local, model: tasks.extraction)
            TaskModelPicker(title: "Categorization", icon: "tag", choices: choices.category,
                            custom: local, model: tasks.category)
            TaskModelPicker(title: "Chat", icon: "sparkles", choices: choices.chat,
                            custom: local, model: tasks.chat, builtIn: "Built-in chat")
            Group {
                Text("Chat is independent of imports. Built-in chat runs on this Mac. Other chat models receive only your new prompt, never the ledger or chat history.")
                if local {
                    Text("Save to use installed Ollama models at 127.0.0.1:11434. No key, cloud requests or OpenAI fallback. Use the pencil to enter a model name.")
                } else {
                    Text("With an enabled key, selecting PDFs may send date labels and candidate months to OpenAI. After Next, masked statement text and matching rules may be sent. Masking can miss personal details. API charges apply. PDFs stay on this Mac.")
                }
            }
            .font(.callout).foregroundStyle(Color.muted)
        }
        .padding(14).paperCard()
    }

    private func save() {
        guard !busy else { return }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await library.saveAiSettings(draft)
                if let saved = library.aiSettings { draft = saved }
            } catch { self.error = error.localizedDescription }
        }
    }
}

private struct TaskModelPicker: View {
    let title: String
    let icon: String
    let choices: [String]
    let custom: Bool
    @Binding var model: String
    var builtIn = "Built-in parser"
    @State private var editing = false
    @State private var name = ""

    var body: some View {
        HStack {
            Image(systemName: icon).frame(width: 18).foregroundStyle(Color.muted)
            Text(title)
            Spacer()
            HStack(spacing: 6) {
                Picker(title, selection: $model) {
                    ForEach(choices, id: \.self) { id in
                        Text(id == "local" ? builtIn : id).tag(id)
                    }
                    if !choices.contains(model) { Text(model).tag(model) }
                }
                .labelsHidden().pickerStyle(.menu).lineLimit(1).truncationMode(.middle)
                .help(model == "local" ? builtIn : model)
                if custom {
                    Button("Custom model for \(title)", systemImage: "pencil") {
                        name = model == "local" ? "" : model
                        editing = true
                    }
                    .labelStyle(.iconOnly).buttonStyle(.borderless).help("Enter an installed model name")
                    .popover(isPresented: $editing) {
                        VStack(alignment: .leading, spacing: 10) {
                            Text("Ollama model · \(title)").font(.headline)
                            TextField("Installed model name", text: $name).textFieldStyle(.roundedBorder)
                            HStack {
                                Spacer()
                                Button("Cancel") { editing = false }.keyboardShortcut(.cancelAction)
                                Button("Use model") {
                                    model = name.trimmingCharacters(in: .whitespacesAndNewlines)
                                    editing = false
                                }
                                .keyboardShortcut(.defaultAction)
                                .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                            }
                        }
                        .frame(width: 270).padding(14)
                    }
                }
            }.frame(width: 250)
        }
    }
}

private struct CategoryContext: View {
    @Binding var rules: [CategoryRule]
    @FocusState private var focused: UUID?

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Text("Category context").font(.headline)
                CountBadge(count: rules.count, tint: .action)
                Spacer()
            }
            Text("On new imports, the first match overrides built-in and AI categories. Matches ignore case. Only matching rules go to the model.")
                .font(.callout).foregroundStyle(Color.muted)
            ForEach($rules) { $rule in
                if let index = rules.firstIndex(where: { $0.id == rule.id }) {
                    HStack(spacing: 6) {
                        Text("Description contains").font(.callout)
                        TextField("GRAB", text: $rule.contains)
                            .textFieldStyle(.roundedBorder).focused($focused, equals: rule.id)
                            .accessibilityLabel("Description contains, rule \(index + 1)")
                        CategoryPicker(selection: $rule.category).frame(width: 154)
                        Button("Move rule up", systemImage: "chevron.up") { rules.swapAt(index, index - 1) }
                            .disabled(index == 0).help("Move rule up")
                        Button("Move rule down", systemImage: "chevron.down") { rules.swapAt(index, index + 1) }
                            .disabled(index == rules.count - 1).help("Move rule down")
                        Button("Remove rule", systemImage: "minus.circle") { rules.remove(at: index) }
                            .foregroundStyle(Color.outgoing).help("Remove rule")
                    }
                    .buttonStyle(.borderless).labelStyle(.iconOnly)
                }
            }
            HStack {
                Button("Add rule", systemImage: "plus") {
                    rules.append(CategoryRule(contains: "", category: .transport))
                }
                .buttonStyle(CapsuleAction()).disabled(rules.count >= 50)
                if rules.isEmpty {
                    Text("Example: GRAB → Transport").font(.callout).foregroundStyle(Color.muted)
                }
            }
        }
        .onChange(of: rules.count) { old, count in
            if count > old { focused = rules.last?.id }
        }
        .padding(14).paperCard()
    }
}
