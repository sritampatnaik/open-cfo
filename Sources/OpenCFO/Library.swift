import OpenCFOStorage
import SwiftUI

typealias Category = OpenCFOStorage.Category

enum LedgerPage: String, CaseIterable {
    case overview = "Overview"
    case transactions = "Transactions"
    case statements = "Statements"
    case netWorth = "Net Worth"

    var symbol: String {
        switch self {
        case .overview: "square.grid.2x2"
        case .transactions: "square.stack.3d.up"
        case .statements: "doc.on.doc"
        case .netWorth: "chart.pie"
        }
    }
}

@MainActor @Observable
final class Library {
    private var store: StatementStore?
    private(set) var openAIMode = OpenAIMode.off {
        didSet {
            if aiSettings?.chatModel(mode: oldValue) != aiSettings?.chatModel(mode: openAIMode) {
                chat.clear()
            }
            if oldValue == .enabled && openAIMode != .enabled && aiSettings?.provider == .openai {
                importGeneration += 1
            }
        }
    }
    private(set) var aiSettings: AISettings? {
        didSet {
            if oldValue != aiSettings { importGeneration += 1 }
            if oldValue?.chatModel(mode: openAIMode) != aiSettings?.chatModel(mode: openAIMode) {
                chat.clear()
            }
            if oldValue?.rules != aiSettings?.rules { chat.invalidate() }
        }
    }
    private(set) var aiModels: AIModels?
    private var importGeneration = 0
    private(set) var portfolio: Portfolio?
    private(set) var brokerBusy = false
    var settingsTab = SettingsTab.ai
    private(set) var statements: [Statement] = [] {
        didSet { chat.invalidate() }
    }
    private var index: MonthSummary.Index = [:]
    private(set) var ready = false
    var error: String?
    var month: String? {
        didSet { if month != oldValue { chat.clear() } }
    }
    var currency = "" {
        didSet { if currency != oldValue { chat.clear() } }
    }
    var selected: UUID?
    var page = LedgerPage.overview
    var category: Category?
    var search = ""
    var showsInspector = false {
        didSet { if showsInspector { showsChat = false } }
    }
    var showsChat = false
    let chat = ChatSession()
    var chatModel: ChatModel { aiSettings?.chatModel(mode: openAIMode) ?? .local }

    func navigate(_ page: LedgerPage, category: Category? = nil) {
        self.page = page
        self.category = category
        search = ""
        closeInspector()
    }

    func inspect(_ row: Entry) {
        selected = row.id
        showsInspector = true
    }

    func closeInspector() {
        selected = nil
        showsInspector = false
    }

    var summary: MonthSummary { index[month ?? ""]?[currency] ?? MonthSummary() }
    // Keep the same group of six visible when selecting any bar in the chart.
    var recentSummaries: [(month: String, summary: MonthSummary)] {
        let available = months.filter { index[$0]?[currency] != nil }
        guard let selected = available.firstIndex(of: month ?? "") else { return [] }
        return available.dropFirst(selected / 6 * 6).prefix(6).reversed().compactMap { key in
            index[key]?[currency].map { (key, $0) }
        }
    }
    var months: [String] { index.keys.sorted(by: >) }
    var currencies: [String] { index[month ?? ""]?.keys.sorted() ?? [] }
    var sources: [Statement] {
        let ids = summary.sources
        return statements.filter { ids.contains($0.id) }
    }

    func refreshSummaries() {
        do { index = try MonthSummary.grouped(statements) }
        catch { self.error = error.localizedDescription }
    }

    func open() async {
        do {
            let local = try StatementStore.local()
            openAIMode = try await local.openAIMode()
            aiModels = try AIModels.available()
            aiSettings = try await local.aiSettings()
            statements = try await local.all()
            index = try MonthSummary.grouped(statements)
            store = local
            ready = true
            select(months.first)
        } catch { self.error = error.localizedDescription }
    }

    func configureOpenAI(_ change: OpenAIChange) async throws {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        do {
            openAIMode = try await store.configureOpenAI(change)
        } catch {
            // Removal pauses automatic imports even if Keychain is locked.
            openAIMode = (try? await store.openAIMode()) ?? .off
            throw error
        }
    }

    func saveAiSettings(_ settings: AISettings) async throws {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        aiSettings = try await store.saveAiSettings(settings)
    }

    func ask(_ question: String, context: String?, using model: ChatModel,
             progress: (String) -> Void) async throws -> ChatReply {
        guard ready else { throw CocoaError(.fileReadUnknown) }
        // A model round trip must not block the actor that saves settings:
        // the core rechecks permission before each follow-up request.
        let chatStore = try StatementStore.local()
        let (steps, continuation) = AsyncStream<String>.makeStream()
        let scope = (month ?? "", currency)
        async let reply = chatStore.chat(question: question, month: scope.0, currency: scope.1,
                                         context: context, using: model, progress: continuation)
        // Drain in order before returning, even if all the steps fit in one UI frame.
        for await step in steps { progress(step) }
        return try await reply
    }

    func applyChat(_ proposal: String) async throws -> String {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        let message = try await store.applyChat(proposal)
        do {
            statements = try await store.all()
            refreshSummaries()
            aiSettings = try await store.aiSettings()
        } catch {
            self.error = "Changes saved, but the workspace couldn’t refresh. \(error.localizedDescription)"
        }
        return message
    }

    struct ImportSnapshot: Sendable {
        let settings: AISettings
        let automatic: Bool
        fileprivate let generation: Int
    }

    var importSnapshot: ImportSnapshot? {
        guard let aiSettings else { return nil }
        return ImportSnapshot(settings: aiSettings, automatic: aiSettings.activeProvider(mode: openAIMode) != nil,
                              generation: importGeneration)
    }

    // Recheck after reading each PDF. Never upgrade an offline batch or switch
    // providers, even if the original provider is selected again before Next.
    func automaticImportsEnabled(for snapshot: ImportSnapshot) async -> Bool {
        guard snapshot.automatic, snapshot.generation == importGeneration, let store,
              let saved = try? await store.aiSettings(), saved == snapshot.settings else { return false }
        if saved.provider == .openai {
            guard (try? await store.openAIMode()) == .enabled, openAIMode == .enabled else { return false }
        }
        return snapshot.generation == importGeneration
    }

    func select(_ newMonth: String?) {
        if month != newMonth {
            category = nil
            search = ""
            closeInspector()
        }
        month = newMonth
        selected = nil
        if !currencies.contains(currency) { currency = currencies.first ?? "" }
    }

    func save(_ statement: Statement, pdf: Data? = nil) async throws {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        if let pdf {
            try await store.insert(statement, pdf: pdf)
            statements.insert(statement, at: 0)
        } else {
            try await store.update(statement)
            if let index = statements.firstIndex(where: { $0.id == statement.id }) {
                statements[index] = statement
            }
            refreshSummaries()
            if !months.contains(month ?? "") || !currencies.contains(currency) {
                select(statement.month)
            } else if let selected, !statement.entries.contains(where: { $0.id == selected && $0.month == month }) {
                self.selected = nil
            }
        }
    }

    func remove(_ statement: Statement) async {
        do {
            guard let store else { return }
            try await store.remove(statement.id)
            statements.removeAll { $0.id == statement.id }
            refreshSummaries()
            select(months.contains(month ?? "") ? month : months.first)
        } catch { self.error = error.localizedDescription }
    }

    func loadPortfolio(_ change: PortfolioChange? = nil) async throws {
        guard let store else { throw CocoaError(.fileReadUnknown) }
        portfolio = try await store.portfolio(change)
        if change != nil { chat.invalidate() }
    }

    func updateBroker(_ provider: String, _ change: BrokerChange) async throws {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        brokerBusy = true
        defer { brokerBusy = false }
        portfolio = try await store.broker(provider, change)
        chat.invalidate()
    }

    func savedReport(kind: String, month: String) async throws -> (report: Report, pdf: Data) {
        guard let store else { throw CocoaError(.fileReadUnknown) }
        let report = try await store.report(kind: kind, month: month)
        let pdf = report.digest.isEmpty ? Data() : try await store.reportPDF(kind: kind, month: month)
        return (report, pdf)
    }

    func saveReport(_ report: Report, pdf: Data) async throws {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        portfolio = try await store.saveReport(report, pdf: pdf)
        chat.invalidate()
    }

    func removeReport(kind: String, month: String) async throws {
        guard let store else { throw CocoaError(.fileWriteUnknown) }
        portfolio = try await store.removeReport(kind: kind, month: month)
        chat.invalidate()
    }

    func document(_ id: String) async throws -> Data {
        guard let store else { throw CocoaError(.fileReadUnknown) }
        return try await store.document(id)
    }
}

func monthLabel(_ month: String) -> String {
    guard month.count == 7, let index = Int(month.suffix(2)), (1...12).contains(index) else { return month }
    var calendar = Calendar(identifier: .gregorian)
    calendar.locale = .current
    return calendar.monthSymbols[index - 1] + " " + month.prefix(4)
}

func money(_ amount: Decimal, _ currency: String) -> String {
    amount.formatted(.currency(code: currency).precision(.fractionLength(2)))
}
