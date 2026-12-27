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
    // Ask for consent when saving the preference, even before a key is enabled.
    private var configuredChat: ChatModel { draft.chatModel(mode: .enabled) }
    private var enablesSummaries: Bool {
        configuredChat.shareSummaries && library.aiSettings?.chatModel(mode: .enabled).shareSummaries != true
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
                let showKey: () -> Void = {
                    keyFocused = true
                    withAnimation { scroll.scrollTo("key", anchor: .bottom) }
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        importCard(showKey: showKey)
                        chatCard(showKey: showKey)
                        CategoryContext(rules: $draft.rules)
                        if draft.provider == .openai || configuredChat.provider == .openai || library.openAIMode != .off {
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
                        Label("Active chat: \(library.chatStatus)", systemImage: "sparkles")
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
                        if enablesImports || enablesChat || enablesSummaries {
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
        .alert(enablesSummaries ? "Share financial summaries with OpenAI?" : "Use your enabled OpenAI key?",
               isPresented: $confirmOpenAI) {
            Button("Cancel", role: .cancel) {}
            Button(enablesSummaries ? "Allow sharing & save" : "Save & use OpenAI") { save() }
        } message: {
            Text([
                enablesImports ? "Future imports may send date labels, masked statement text and matching rules to OpenAI." : nil,
                enablesChat || enablesSummaries ? openAIChatDisclosure : nil,
                "API charges apply."
            ].compactMap { $0 }.joined(separator: " "))
        }
    }

    private var openAIChatDisclosure: String {
        configuredChat.shareSummaries
            ? "With an enabled key, Ask CFO sends your question to OpenAI. \(ChatModel.summaryDisclosure)"
            : "With an enabled key, OpenAI receives only your question. Tool results and chat history stay on this Mac."
    }

    private func providerHeader(_ title: String, provider: Binding<AIProvider>, showKey: @escaping () -> Void) -> some View {
        HStack {
            Text(title).font(.headline)
            if provider.wrappedValue == .openai {
                Button(library.openAIMode == .off ? "Add API key" : "Manage key", systemImage: "key", action: showKey)
                    .buttonStyle(.link).font(.callout)
            }
            Spacer()
            Picker("\(title) provider", selection: provider) {
                Text("OpenAI").tag(AIProvider.openai)
                Text("Ollama").tag(AIProvider.ollama)
            }
            .labelsHidden().pickerStyle(.segmented).frame(width: 250)
        }
    }

    private func importCard(showKey: @escaping () -> Void) -> some View {
        let local = draft.provider == .ollama
        let choices = local ? models.ollama : models.openai
        let tasks = local ? $draft.ollama : $draft.openai
        let provider = Binding(get: { draft.provider }, set: { draft.selectImportProvider($0) })
        return VStack(alignment: .leading, spacing: 10) {
            providerHeader("Imports", provider: provider, showKey: showKey)
            Divider()
            TaskModelPicker(title: "Statement month", icon: "calendar", choices: choices.month,
                            custom: local, model: tasks.month)
            TaskModelPicker(title: "Transaction extraction", icon: "doc.text", choices: choices.extraction,
                            custom: local, model: tasks.extraction)
            TaskModelPicker(title: "Categorization", icon: "tag", choices: choices.category,
                            custom: local, model: tasks.category)
            Group {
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

    private func chatCard(showKey: @escaping () -> Void) -> some View {
        let local = draft.selectedChatProvider == .ollama
        let choices = local ? models.ollama : models.openai
        let tasks = local ? $draft.ollama : $draft.openai
        let provider = Binding<AIProvider?>(get: { configuredChat.provider }, set: { selection in
            guard selection != configuredChat.provider else { return }
            draft.shareSummaries = false
            guard let selection else {
                tasks.chat.wrappedValue = "local"
                return
            }
            draft.selectedChatProvider = selection
            let model = selection == .ollama ? $draft.ollama.chat : $draft.openai.chat
            let options = selection == .ollama ? models.ollama.chat : models.openai.chat
            if model.wrappedValue == "local", let first = options.first(where: { $0 != "local" }) {
                model.wrappedValue = first
            }
        })
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Ask CFO").font(.headline)
                if configuredChat.provider == .openai {
                    Button(library.openAIMode == .off ? "Add API key" : "Manage key", systemImage: "key", action: showKey)
                        .buttonStyle(.link).font(.callout)
                }
                Spacer()
                Picker("Chat provider", selection: provider) {
                    Text("Built-in").tag(nil as AIProvider?)
                    Text("OpenAI").tag(AIProvider?.some(.openai))
                    Text("Ollama").tag(AIProvider?.some(.ollama))
                }
                .labelsHidden().pickerStyle(.segmented).frame(width: 250)
            }
            if configuredChat.provider != nil {
                Divider()
                TaskModelPicker(title: "Chat model", icon: "sparkles", choices: choices.chat.filter { $0 != "local" },
                                custom: local, model: tasks.chat)
            }
            if configuredChat.provider == .openai {
                Toggle("Share calculated financial summaries with OpenAI", isOn: $draft.shareSummaries)
                Text(openAIChatDisclosure).font(.callout).foregroundStyle(Color.muted)
            } else if configuredChat.provider == nil {
                Text("Built-in chat runs offline. Choose OpenAI or Ollama to combine tools in one question.")
                    .font(.callout).foregroundStyle(Color.muted)
            } else {
                Text("Choose an installed Ollama model that supports tool calling. \(configuredChat.disclosure)")
                    .font(.callout).foregroundStyle(Color.muted)
            }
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
                        Text(id == "local" ? "Built-in parser" : id).tag(id)
                    }
                    if !choices.contains(model) { Text(model).tag(model) }
                }
                .labelsHidden().pickerStyle(.menu).lineLimit(1).truncationMode(.middle)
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
