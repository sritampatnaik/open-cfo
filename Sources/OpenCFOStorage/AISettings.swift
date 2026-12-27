import Foundation

public enum AIProvider: String, Codable, Sendable {
    case openai, ollama
}

public struct TaskModels<Value: Codable & Equatable & Sendable>: Codable, Equatable, Sendable {
    public var month: Value
    public var extraction: Value
    public var category: Value
    public var chat: Value
}

public struct AIModels: Decodable, Sendable {
    public let openai: TaskModels<[String]>
    public let ollama: TaskModels<[String]>

    public static func available() throws -> AIModels {
        try JSONDecoder().decode(Self.self, from: RustCore.raw("aiModels", nil as String?))
    }

    // Callers without a ledger (including standalone parser clients) still use
    // the core's defaults, not a second, hard-coded model list.
    func defaults() throws -> AISettings {
        func first(_ choices: TaskModels<[String]>) throws -> TaskModels<String> {
            guard let month = choices.month.first, let extraction = choices.extraction.first,
                  let category = choices.category.first else {
                throw CoreError(errorDescription: "No import models available.")
            }
            return TaskModels(month: month, extraction: extraction, category: category, chat: "local")
        }
        return try AISettings(provider: .openai, openai: first(openai), ollama: first(ollama), rules: [])
    }
}

public struct ChatModel: Equatable, Sendable {
    public let provider: AIProvider?
    public let model: String
    public let shareSummaries: Bool

    init(provider: AIProvider?, model: String, shareSummaries: Bool = false) {
        self.provider = provider
        self.model = model
        self.shareSummaries = provider == .openai && model != "local" && shareSummaries
    }

    public static let local = ChatModel(provider: nil, model: "local")
}

public struct CategoryRule: Codable, Identifiable, Equatable, Sendable {
    // A stable editing identity, never included in settings or prompts.
    public let id = UUID()
    public var contains: String
    public var category: Category

    private enum CodingKeys: String, CodingKey { case contains, category }

    public init(contains: String, category: Category) {
        self.contains = contains
        self.category = category
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.contains == rhs.contains && lhs.category == rhs.category
    }
}

public struct AISettings: Codable, Equatable, Sendable {
    public var provider: AIProvider
    public var openai: TaskModels<String>
    public var ollama: TaskModels<String>
    public var rules: [CategoryRule]
    public var chatProvider: AIProvider?
    public var shareSummaries = false

    public var selectedChatProvider: AIProvider {
        get { chatProvider ?? provider }
        set { chatProvider = newValue }
    }

    public mutating func selectImportProvider(_ selection: AIProvider) {
        guard selection != provider else { return }
        // Legacy settings used the import provider for both tasks.
        if chatProvider == nil { chatProvider = provider }
        provider = selection
    }

    public func automaticImportsEnabled(mode: OpenAIMode) -> Bool {
        provider == .ollama || mode == .enabled
    }

    public func activeProvider(mode: OpenAIMode) -> AIProvider? {
        guard automaticImportsEnabled(mode: mode) else { return nil }
        let tasks = provider == .openai ? openai : ollama
        return [tasks.month, tasks.extraction, tasks.category].allSatisfy { $0 == "local" } ? nil : provider
    }

    public func chatModel(mode: OpenAIMode) -> ChatModel {
        let chat = selectedChatProvider
        let model = chat == .openai ? openai.chat : ollama.chat
        guard model != "local", chat != .openai || mode == .enabled else { return .local }
        return ChatModel(provider: chat, model: model, shareSummaries: shareSummaries)
    }
}

extension AISettings {
    public init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        provider = try values.decode(AIProvider.self, forKey: .provider)
        openai = try values.decode(TaskModels<String>.self, forKey: .openai)
        ollama = try values.decode(TaskModels<String>.self, forKey: .ollama)
        rules = try values.decode([CategoryRule].self, forKey: .rules)
        chatProvider = try values.decodeIfPresent(AIProvider.self, forKey: .chatProvider)
        shareSummaries = try values.decodeIfPresent(Bool.self, forKey: .shareSummaries) ?? false
    }
}
