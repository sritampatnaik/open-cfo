import XCTest
@testable import OpenCFOStorage
#if os(macOS)
import PDFKit
#endif

final class StatementTests: XCTestCase {
    private let example = """
        DBS Savings Account Statement SGD
        Period: 01/12/2025 to 31/01/2026
        Date Description Amount Balance
        Opening balance 120.00
        31 Dec Cafe 5.00 115.00
        01 Jan Salary 1,100.43 1,215.43
        03 Jan MRT 12.31 DR 1,203.12
        04 Jan Credit Card Payment -100.00 1,103.12
        31 Jan Closing balance 1,103.12
        """

    private func parse(_ text: String, id: String = "one") throws -> ParseResult {
        try StatementParser.parse(text: text, filename: "April's savings.pdf", id: id)
    }

    func testMonthBridgeRequiresConfirmationWithoutHeaderEvidence() throws {
        let hint = try StatementParser.detectMonth(text: example, filename: "statement.pdf")
        XCTAssertEqual(hint.month, "2026-01")
        XCTAssertEqual(hint.bank, "DBS")
        XCTAssertEqual(hint.currency, "SGD")
        XCTAssertFalse(hint.currencyDefaulted)
        XCTAssertFalse(hint.source.isEmpty)
        let unknown = try StatementParser.detectMonth(text: "03/01/2026 Cafe -12.00", filename: "statement.pdf")
        XCTAssertTrue(unknown.month.isEmpty)
        XCTAssertEqual(unknown.currency, "SGD")
        XCTAssertTrue(unknown.currencyDefaulted)

        let text = "DBS Savings Account SGD\n31 Dec Cafe -10.00\n02 Jan Salary +100.00"
        var statement = try StatementParser.parse(text: text, filename: "statement.pdf", id: "one",
                                                  month: "2026-01").statement
        XCTAssertEqual(statement.entries.map(\.date), ["2025-12-31", "2026-01-02"])
        XCTAssertEqual(statement.month, "2026-01")
        XCTAssertThrowsError(try StatementParser.parse(text: text, filename: "statement.pdf", id: "one", month: ""))

        let postings = statement.entries
        try statement.assignMonth("2024-02")
        XCTAssertEqual(statement.start, "2024-02-01")
        XCTAssertEqual(statement.end, "2024-02-29")
        XCTAssertEqual(statement.entries, postings)
        XCTAssertThrowsError(try statement.assignMonth("2200-01"))
        XCTAssertEqual(statement.month, "2024-02")
    }

    func testStatementReviewFlowUsesAllPostingDatesAndLiveEdits() throws {
        var draft = try parse(example).statement
        let flow = try draft.cashFlow()
        XCTAssertEqual(flow.directions, [.outflow, .inflow, .outflow, .transfer])
        XCTAssertEqual(flow.inflow, Decimal(110043) / 100)
        XCTAssertEqual(flow.outflow, Decimal(1731) / 100)
        draft.entries[0].cents = 125
        draft.entries[1].category = .transfer
        draft.entries[2].cents = 0
        let edited = try draft.cashFlow()
        XCTAssertEqual(edited.directions, [.inflow, .transfer, .unassigned, .transfer])
        XCTAssertEqual(edited.inflow, Decimal(125) / 100)
        XCTAssertEqual(edited.outflow, 0)
        XCTAssertNotNil(draft.validationError)
    }

    func testReviewSnapshotFollowsNestedEditsAndKeepsValidationInSync() throws {
        var review = StatementReview(try parse(example).statement)
        XCTAssertNil(review.validationError)
        XCTAssertEqual(review.flow?.transfers, 1)
        review.statement.entries[0].detail = ""
        review.statement.entries[2].cents = 0
        XCTAssertEqual(review.flow?.invalidRows, [0, 2])
        XCTAssertEqual(review.validationError, review.statement.validationError)
        review.statement.bank = ""
        XCTAssertEqual(review.flow?.detailsError, review.statement.validationError)
        review.statement.bank = "DBS"
        review.statement.entries.removeFirst()
        XCTAssertEqual(review.flow?.invalidRows, [1])
        review.statement.entries[1].cents = -1200
        review.statement.entries[2].category = .bills
        XCTAssertEqual(review.flow?.transfers, 0)
        XCTAssertEqual(review.flow?.outflow, 112)
        XCTAssertNil(review.validationError)
        XCTAssertEqual(review.validationError, review.statement.validationError)
    }

    func testOpenAIDefaultsToOfflineAndRejectsInvalidKeys() async throws {
        let store = try StatementStore()
        let mode = try await store.openAIMode()
        XCTAssertEqual(mode, .off)
        let draft = try parse(example + "\n02 Jan Books 1234567890 -12.00")
        XCTAssertTrue(draft.statement.entries.last?.detail.contains("1234567890") == true)
        do {
            _ = try await store.configureOpenAI(.save("invalid"))
            XCTFail("Invalid keys must not be saved")
        } catch {
            XCTAssertEqual(error.localizedDescription, "Enter a valid OpenAI API key starting with sk-.")
        }
        let paused = try await store.configureOpenAI(.pause)
        XCTAssertEqual(paused, .off)
    }

    func testModelChoicesAndRulesRoundTripWithoutChangingKeyMode() async throws {
        let store = try StatementStore()
        let models = try AIModels.available()
        var settings = try await store.aiSettings()
        XCTAssertEqual(settings, try models.defaults())
        XCTAssertFalse(settings.automaticImportsEnabled(mode: .off))
        XCTAssertFalse(settings.automaticImportsEnabled(mode: .paused))
        XCTAssertEqual(settings.activeProvider(mode: .enabled), .openai)
        XCTAssertTrue(models.openai.category.contains("local"))
        settings.openai.category = "local"
        settings.provider = .ollama
        settings.ollama.extraction = "custom:8b"
        settings.rules = [CategoryRule(contains: "  GRAB ", category: .transport)]
        let saved = try await store.saveAiSettings(settings)
        XCTAssertEqual(saved.rules, [CategoryRule(contains: "GRAB", category: .transport)])
        XCTAssertEqual(saved.ollama.extraction, "custom:8b")
        XCTAssertEqual(saved.openai.category, "local")
        XCTAssertTrue(saved.automaticImportsEnabled(mode: .off))
        XCTAssertEqual(saved.activeProvider(mode: .paused), .ollama)
        let mode = try await store.openAIMode()
        XCTAssertEqual(mode, .off)

        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(saved)) as? [String: Any])
        XCTAssertEqual(Set(object.keys), ["provider", "openai", "ollama", "rules", "shareSummaries"])
        XCTAssertEqual(object["shareSummaries"] as? Bool, false)
        XCTAssertEqual(object["rules"] as? [[String: String]], [["contains": "GRAB", "category": "Transport"]])
        for invalid in [" ", "grab", String(repeating: "x", count: 81)] {
            var draft = saved
            draft.rules.append(CategoryRule(contains: invalid, category: .dining))
            do {
                _ = try await store.saveAiSettings(draft)
                XCTFail("Invalid rules must not overwrite the saved settings")
            } catch is CoreError {}
        }
        let reloaded = try await store.aiSettings()
        XCTAssertEqual(reloaded, saved)
    }

    func testOfflineRulesHonorOrderAndCurrencyOverrideWithoutChangingReviewedRows() async throws {
        let store = try StatementStore()
        var settings = try await store.aiSettings()
        settings.rules = [
            CategoryRule(contains: "grab food", category: .dining),
            CategoryRule(contains: "GRAB", category: .transport)
        ]
        settings = try await store.saveAiSettings(settings)
        let text = "DBS Savings Account USD\n03 Jan Grab Food -12.00\n05 Jan Grab Ride -6.00"
        let pdf = Data(text.utf8)
        let hint = try StatementParser.detectMonth(text: text, filename: "test.pdf", settings: settings)
        XCTAssertEqual(hint.currency, "USD")
        XCTAssertFalse(hint.currencyDefaulted)
        let codes = try StatementParser.currencies()
        XCTAssertEqual(codes.first, "SGD")
        XCTAssertTrue(codes.contains("EUR"))
        func extract() throws -> Statement {
            try StatementParser.parse(text: text, filename: "test.pdf", id: RustCore.digest(pdf), automatic: false,
                                      month: "2026-01", currency: "EUR", settings: settings).statement
        }
        var reviewed = try extract()
        XCTAssertEqual(reviewed.currency, "EUR")
        XCTAssertEqual(reviewed.entries.map(\.category), [.dining, .transport])
        let first = try XCTUnwrap(reviewed.entries.indices.first)
        reviewed.entries[first].category = .other
        reviewed.currency = "GBP"
        try await store.insert(reviewed, pdf: pdf)
        settings.rules.reverse()
        settings = try await store.saveAiSettings(settings)
        XCTAssertEqual(try extract().entries.map(\.category), [.transport, .transport])
        let saved = try await store.all()
        XCTAssertEqual(saved, [reviewed])
    }

    func testChatModelsAreOptInAndIndependentOfImports() async throws {
        let store = try StatementStore()
        let models = try AIModels.available()
        var settings = try await store.aiSettings()
        XCTAssertEqual(settings.openai.chat, "local")
        XCTAssertEqual(settings.ollama.chat, "local")
        XCTAssertEqual(settings.chatModel(mode: .enabled), .local)
        let openai = try XCTUnwrap(models.openai.chat.first { $0 != "local" })
        settings.openai = TaskModels(month: "local", extraction: "local", category: "local", chat: openai)
        settings = try await store.saveAiSettings(settings)
        XCTAssertNil(settings.activeProvider(mode: .enabled))
        XCTAssertEqual(settings.chatModel(mode: .enabled), ChatModel(provider: .openai, model: openai))
        XCTAssertEqual(settings.chatModel(mode: .off), .local)
        XCTAssertEqual(settings.chatModel(mode: .paused), .local)
        let offline = try await store.chat(question: "What's my net worth?", month: "", currency: "",
                                           using: settings.chatModel(mode: .off))
        XCTAssertNil(offline.proposal)
        settings.provider = .ollama
        settings.ollama.chat = try XCTUnwrap(models.ollama.chat.first { $0 != "local" })
        settings = try await store.saveAiSettings(settings)
        XCTAssertEqual(settings.chatModel(mode: .paused), ChatModel(provider: .ollama, model: settings.ollama.chat))
        do {
            _ = try await store.chat(question: "What's my net worth?", month: "", currency: "", using: .local)
            XCTFail("A stale model selection must not route a question to a new provider")
        } catch is CoreError {}
    }

    func testLegacyImportProviderChangePinsChatWithoutEnablingSharing() throws {
        let legacy = """
        {
          "provider": "ollama", "rules": [],
          "ollama": {"month": "local", "extraction": "local", "category": "local", "chat": "custom:8b"},
          "openai": {"month": "local", "extraction": "local", "category": "local", "chat": "local"}
        }
        """
        var settings = try JSONDecoder().decode(AISettings.self, from: Data(legacy.utf8))
        XCTAssertNil(settings.chatProvider)
        XCTAssertFalse(settings.shareSummaries)
        XCTAssertEqual(settings.selectedChatProvider, .ollama)
        settings.selectImportProvider(.openai)
        XCTAssertEqual(settings.provider, .openai)
        XCTAssertEqual(settings.chatProvider, .ollama)
        XCTAssertEqual(settings.chatModel(mode: .enabled), ChatModel(provider: .ollama, model: "custom:8b"))
        settings.selectedChatProvider = .openai
        settings.selectImportProvider(.ollama)
        XCTAssertEqual(settings.chatProvider, .openai)
        XCTAssertEqual(settings.chatModel(mode: .enabled), .local)
    }

    func testSummaryConsentOnlyAppliesToActiveOpenAIChat() async throws {
        let store = try StatementStore()
        let models = try AIModels.available()
        var settings = try await store.aiSettings()
        let openai = try XCTUnwrap(models.openai.chat.first { $0 != "local" })
        settings.openai.chat = openai
        settings.ollama.chat = "custom-tools:8b"
        settings.selectImportProvider(.ollama)
        XCTAssertEqual(settings.chatProvider, .openai)
        XCTAssertFalse(settings.chatModel(mode: .enabled).shareSummaries)
        settings.shareSummaries = true
        _ = try await store.saveAiSettings(settings)
        let saved = try await store.aiSettings()
        XCTAssertEqual(saved, settings)
        XCTAssertEqual(saved.activeProvider(mode: .enabled), .ollama)
        XCTAssertEqual(saved.chatModel(mode: .enabled), ChatModel(provider: .openai, model: openai, shareSummaries: true))
        XCTAssertEqual(saved.chatModel(mode: .off), .local)
        XCTAssertEqual(saved.chatModel(mode: .paused), .local)
        let mode = try await store.openAIMode()
        XCTAssertEqual(mode, .off)

        settings.openai.chat = "local"
        XCTAssertEqual(settings.chatModel(mode: .enabled), .local)
        let builtIn = try await store.saveAiSettings(settings)
        XCTAssertFalse(builtIn.shareSummaries)
        settings.openai.chat = openai
        settings.selectedChatProvider = .ollama
        settings.selectImportProvider(.openai)
        XCTAssertEqual(settings.activeProvider(mode: .enabled), .openai)
        XCTAssertEqual(settings.chatModel(mode: .enabled), ChatModel(provider: .ollama, model: "custom-tools:8b"))
        XCTAssertFalse(settings.chatModel(mode: .paused).shareSummaries)
        let ollama = try await store.saveAiSettings(settings)
        XCTAssertFalse(ollama.shareSummaries)
        XCTAssertEqual(ollama.chatProvider, .ollama)
        XCTAssertEqual(ollama.openai.chat, openai)
    }

    func testChatRequestIncludesBooleanSummaryConsent() throws {
        struct Payload: Decodable {
            let provider: String
            let model: String
            let shareSummaries: Bool
        }
        func payload(_ selection: ChatModel) throws -> Payload {
            let input = ChatRequest(question: "Compare spending", month: "2026-01", currency: "SGD",
                                    context: nil, using: selection)
            return try JSONDecoder().decode(Payload.self, from: JSONEncoder().encode(input))
        }
        let shared = try payload(ChatModel(provider: .openai, model: "example", shareSummaries: true))
        XCTAssertEqual(shared.provider, "openai")
        XCTAssertEqual(shared.model, "example")
        XCTAssertTrue(shared.shareSummaries)
        XCTAssertFalse(try payload(ChatModel(provider: .openai, model: "example")).shareSummaries)
        XCTAssertFalse(try payload(ChatModel(provider: .ollama, model: "custom:8b", shareSummaries: true)).shareSummaries)
        XCTAssertFalse(try payload(.local).shareSummaries)
        XCTAssertEqual(try payload(.local).provider, "local")
    }

    func testChatAnswersYearlyMerchantQuestionAcrossTheRustBridge() async throws {
        let store = try StatementStore()
        let pdf = Data("yearly chat".utf8)
        var statement = try parse(example, id: RustCore.digest(pdf)).statement
        let year = Calendar(identifier: .gregorian).component(.year, from: Date())
        statement.entries = [
            Entry(date: "\(year - 1)-12-31", detail: "GRAB", cents: -400, category: .transport),
            Entry(date: "\(year)-01-01", detail: "GrabFood", cents: -900, category: .dining),
            Entry(date: "\(year)-01-01", detail: "Grab ride", cents: -500, category: .transport)
        ]
        try await store.insert(statement, pdf: pdf)
        let (steps, progress) = AsyncStream<String>.makeStream()
        let answer = try await store.chat(question: "how much did I spend on grab this whole year",
                                          month: "\(year - 1)-12", currency: "SGD", using: .local, progress: progress)
        var history: [String] = []
        for await step in steps { history.append(step) }
        XCTAssertEqual(history, ["Reading your question…", "Calculating totals…"])
        XCTAssertTrue(answer.text.contains("Spent 14.00"))
        XCTAssertEqual(answer.lines, ["Jan \(year)   14.00"])
        XCTAssertNil(answer.proposal)
    }

    func testRejectedChatFinishesProgressWithoutLeakingIntoNextRequest() async throws {
        let store = try StatementStore()
        let (steps, progress) = AsyncStream<String>.makeStream()
        do {
            _ = try await store.chat(question: "", month: "", currency: "", using: .local, progress: progress)
            XCTFail("Expected an empty question to fail")
        } catch is CoreError {}
        _ = try await store.chat(question: "What's my net worth?", month: "", currency: "", using: .local)
        for await _ in steps { XCTFail("Unexpected progress for a rejected question") }
    }

    func testChatPreviewsAndAppliesOnlyUnchangedTransactions() async throws {
        let store = try StatementStore()
        let pdf = Data("chat".utf8)
        var statement = try parse(example, id: RustCore.digest(pdf)).statement
        statement.entries = [
            Entry(date: "2025-12-31", detail: "GRAB", cents: -400, category: .transport),
            Entry(date: "2026-01-03", detail: "GRAB", cents: -900, category: .transport),
            Entry(date: "2026-01-04", detail: "Cafe", cents: -500, category: .dining)
        ]
        try await store.insert(statement, pdf: pdf)
        func ask(_ question: String) async throws -> ChatReply {
            try await store.chat(question: question, month: "2026-01", currency: "SGD", using: .local)
        }
        let answer = try await ask("Where did my money go?")
        XCTAssertFalse(answer.text.isEmpty)
        XCTAssertFalse(answer.lines.isEmpty)
        XCTAssertNil(answer.proposal)
        let preview = try await ask("Categorize GRAB as Travel")
        let proposal = try XCTUnwrap(preview.proposal)
        XCTAssertTrue(preview.lines.contains { $0.contains("Transport") && $0.contains("Travel") })
        let original = try await store.all()
        XCTAssertEqual(original, [statement])

        statement.entries[1].category = .shopping
        try await store.update(statement)
        do {
            _ = try await store.applyChat(proposal)
            XCTFail("Do not overwrite an edit made after the preview")
        } catch is CoreError {}
        let updated = try await store.all()
        XCTAssertEqual(updated, [statement])
        let refreshed = try await ask("Categorize GRAB as Travel")
        let result = try await store.applyChat(XCTUnwrap(refreshed.proposal))
        XCTAssertFalse(result.isEmpty)
        statement.entries[1].category = .travel
        let saved = try await store.all()
        XCTAssertEqual(saved, [statement])

        let rule = try await ask("Always categorize GRAB as Transport")
        let before = try await store.aiSettings()
        XCTAssertTrue(before.rules.isEmpty)
        _ = try await store.applyChat(XCTUnwrap(rule.proposal))
        let after = try await store.aiSettings()
        XCTAssertEqual(after.rules.first?.contains.uppercased(), "GRAB")
        XCTAssertEqual(after.rules.first?.category, .transport)
        let unchanged = try await store.all()
        XCTAssertEqual(unchanged, [statement])
    }

    func testCrossYearAndExactMonthlyTotals() throws {
        let statement = try parse(example).statement
        XCTAssertNil(statement.validationError)
        XCTAssertEqual(statement.bank, "DBS")
        XCTAssertEqual(statement.kind, .debit)
        XCTAssertEqual(statement.start, "2025-12-01")
        XCTAssertEqual(statement.end, "2026-01-31")
        XCTAssertEqual(statement.month, "2026-01")
        XCTAssertEqual(statement.entries.map(\.cents), [-500, 110043, -1231, -10000])
        XCTAssertEqual(statement.entries.map(\.category), [.dining, .income, .transport, .transfer])
        XCTAssertEqual(statement.entries.first?.month, "2025-12")
        var other = statement
        other.currency = "USD"
        let grouped = try MonthSummary.grouped([statement, other])
        let summary = try XCTUnwrap(grouped["2026-01"]?["SGD"])
        XCTAssertEqual(grouped["2025-12"]?["SGD"]?.sources, [statement.id])
        XCTAssertEqual(summary.inflow, Decimal(110043) / 100)
        XCTAssertEqual(summary.outflow, Decimal(1231) / 100)
        XCTAssertEqual(summary.entries.count, 3)
        XCTAssertEqual(summary.spending, [.transport: Decimal(1231) / 100])
    }

    func testCardSignsPostedDatesAndUncertainty() throws {
        let result = try parse("""
            OCBC Credit Card Statement S$
            Statement Date 30 April 2026
            03 APR 02 APR Amazon 32.15
            04 APR Refund 12.15 CR
            05/04/2026 Cafe ($4.50)
            2026-04-06 NETFLIX -SGD 15.50
            31/04/2026 invalid 12.00
            """)
        XCTAssertEqual(result.statement.kind, .credit)
        XCTAssertEqual(result.statement.start, "2026-04-03")
        XCTAssertEqual(result.statement.end, "2026-04-30")
        XCTAssertEqual(result.statement.entries.map(\.cents), [-3215, 1215, -450, -1550])
        XCTAssertEqual(result.statement.entries.first?.category, .shopping)
        XCTAssertEqual(result.statement.entries.last?.category, .subscriptions)
        XCTAssertEqual(result.warnings.count, 3)
    }

    func testPDFKitMergedRows() throws {
        let result = try parse("""
            DBS Savings Account Statement SGD Period: 01/01/2026 to 31/01/2026
            01/01/2026 Salary +1500.00 03/01/2026 Cafe -25.10
            """)
        XCTAssertEqual(result.statement.entries.map(\.date), ["2026-01-01", "2026-01-03"])
        XCTAssertEqual(result.statement.entries.map(\.cents), [150000, -2510])
        XCTAssertEqual(result.statement.entries.map(\.category), [.income, .dining])
    }

    func testRegeneratedPDFWithSamePostings() throws {
        let saved = try parse(example).statement
        var regenerated = try parse(example, id: "two").statement
        regenerated.entries.reverse()
        regenerated.entries[0].category = .other
        XCTAssertTrue(try saved.resembles(regenerated))
        regenerated.entries[0].cents += 1
        XCTAssertFalse(try saved.resembles(regenerated))
    }

    func testAmbiguousStatementsRequireCorrection() throws {
        XCTAssertEqual(Entry.parseCents("-25.1"), -2510)
        XCTAssertNil(Entry.parseCents("25.123"))
        var statement = try parse("01/04/26 Unclassified +1.00").statement
        XCTAssertEqual(statement.entries.first?.category, .other)
        XCTAssertEqual(statement.kind, .unknown)
        XCTAssertNotNil(statement.validationError)
        statement.kind = .debit
        statement.bank = "Test"
        statement.currency = "SGD"
        XCTAssertNil(statement.validationError)
        statement.start = "2026-02-29"
        XCTAssertNotNil(statement.validationError)
        XCTAssertTrue(try parse("No rows").statement.entries.isEmpty)
    }

    func testCardRepaymentAndSalaryTransferAreDistinct() throws {
        let card = try parse("""
            OCBC Credit Card Statement SGD
            01/04/2026 - 30/04/2026
            02 Apr Payment Received 110.00 CR
            """)
        XCTAssertTrue(card.warnings.isEmpty)
        XCTAssertEqual(card.statement.entries.first?.category, .transfer)
        XCTAssertEqual(Category.suggest(for: "Transfer Salary"), .income)
        XCTAssertEqual(Category.suggest(for: "Transfer Rent"), .housing)
    }

    func testStoreReopenEditDeleteDuplicateAndPDFIntegrity() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let pdf = Data([0, 1, 255, 0])
        var statement = try parse(example, id: RustCore.digest(pdf)).statement
        do {
            let store = try StatementStore(path: file.path)
            try await store.insert(statement, pdf: pdf)
            do {
                try await store.insert(statement, pdf: pdf)
                XCTFail("Duplicate should not overwrite original")
            } catch let failure as CoreError {
                XCTAssertEqual(failure.errorDescription, "This statement is already saved.")
            }
        }
        let store = try StatementStore(path: file.path)
        statement.entries[0].category = .other
        try await store.update(statement)
        let rows = try await store.all()
        let saved = try await store.document(statement.id)
        XCTAssertEqual(rows, [statement])
        XCTAssertEqual(saved, pdf)
        try await store.remove(statement.id)
        let empty = try await store.all()
        XCTAssertTrue(empty.isEmpty)
    }

    #if os(macOS)
    private func writePDF(_ pages: [String], to file: URL) throws {
        var bounds = CGRect(x: 0, y: 0, width: 640, height: 840)
        let context = try XCTUnwrap(CGContext(file as CFURL, mediaBox: &bounds, nil))
        let font = CTFontCreateWithName("Helvetica" as CFString, 14, nil)
        for page in pages {
            context.beginPDFPage(nil)
            for (index, line) in page.components(separatedBy: "\n").enumerated() {
                context.textPosition = CGPoint(x: 30, y: 800 - index * 20)
                let text = NSAttributedString(string: line, attributes: [.font: font])
                CTLineDraw(CTLineCreateWithAttributedString(text), context)
            }
            context.endPDFPage()
        }
        context.closePDF()
    }

    func testLocalReportPDFsKeepReviewedBytesAndCountOnlyLatestBalances() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".pdf")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = try StatementStore()
        let reader = PDFReader {
            XCTFail("Reports must not consult automatic transaction import settings")
            return false
        }
        try writePDF(["Endowus\nStatement Date 31/01/2024", "Growth CPF SGD 1,200.00"], to: file)
        let january = try await reader.report(file, kind: "endowus")
        XCTAssertEqual(january.report.month, "2024-01")
        XCTAssertEqual(january.report.rows.map(\.funding), ["CPF"])
        XCTAssertEqual(january.report.rows.map(\.amount), ["1200.00"])
        XCTAssertEqual(january.report.digest, try RustCore.digest(january.pdf))
        XCTAssertEqual(january.report.filename, file.lastPathComponent)

        try writePDF(["Endowus\nStatement Date 31/03/2024", "Growth Cash SGD 200.00\nIncome SRS SGD 500.00"], to: file)
        var march = try await reader.report(file, kind: "endowus")
        XCTAssertEqual(march.report.rows.map(\.funding), ["Cash", "SRS"])
        let income = try XCTUnwrap(march.report.rows.firstIndex { $0.funding == "SRS" })
        march.report.rows[income].included = false
        _ = try await store.saveReport(march.report, pdf: march.pdf)
        let portfolio = try await store.saveReport(january.report, pdf: january.pdf)
        XCTAssertEqual(portfolio.reports?.months, ["2024-03", "2024-01"])
        XCTAssertTrue(portfolio.reports?.missing.contains("2024-02") == true)
        XCTAssertEqual(portfolio.reports?.endowus?.month, "2024-03")
        XCTAssertEqual(portfolio.brokerTotal, 20000)
        XCTAssertEqual(portfolio.total, 20000)
        let original = try await store.reportPDF(kind: "endowus", month: january.report.month)
        XCTAssertEqual(original, january.pdf)
        let saved = try await store.report(kind: "endowus", month: march.report.month)
        XCTAssertEqual(saved.rows.map(\.included), [true, false])
        do {
            _ = try await store.saveReport(saved, pdf: january.pdf)
            XCTFail("A report must keep its matching PDF")
        } catch is CoreError {}

        try writePDF(["CPF\nStatement Date 31/03/2024", "Ordinary Account 80.00\nSpecial Account 10.00\nMediSave Account 5.00"], to: file)
        let cpf = try await reader.report(file, kind: "cpf")
        XCTAssertEqual(cpf.report.rows.map(\.amount), ["80.00", "10.00", "5.00"])
        let combined = try await store.saveReport(cpf.report, pdf: cpf.pdf)
        XCTAssertEqual(combined.total, 29500)
        XCTAssertEqual(combined.brokerTotal, 20000)
        let missing = try await store.portfolio(.base("USD"))
        XCTAssertEqual(missing.foreignCurrencies, ["SGD"])
        XCTAssertEqual(missing.missingValueCount, 2)
        let previous = try await store.removeReport(kind: "endowus", month: "2024-03")
        XCTAssertEqual(previous.reports?.endowus?.total, 120000)
        let statements = try await store.all()
        XCTAssertTrue(statements.isEmpty)
    }

    func testPreviewUsesPageOneAndChecksIdentityBeforeExtraction() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appendingPathComponent("statement.pdf")
        try writePDF(["DBS Savings Account SGD", "Statement Date 31/01/2026\n03/01/2026 Cafe -12.00"], to: file)
        let reader = PDFReader {
            XCTFail("Rejected PDFs must not reach the automatic import step")
            return false
        }
        let preview = try await reader.preview(file, excluding: [])
        XCTAssertEqual(preview.hint.bank, "DBS")
        XCTAssertTrue(preview.hint.month.isEmpty)
        XCTAssertEqual(preview.id, try RustCore.digest(Data(contentsOf: file)))
        do {
            _ = try await reader.preview(file, excluding: [preview.id], automatic: true)
            XCTFail("Expected duplicate")
        } catch PDFReadError.duplicate {}

        let draft = try await reader.extract(file, excluding: [], month: "2026-02", matching: preview.id).statement
        XCTAssertEqual(draft.id, preview.id)
        XCTAssertEqual(draft.month, "2026-02")
        XCTAssertEqual(draft.entries.map(\.date), ["2026-01-03"])

        try writePDF([example], to: file)
        do {
            _ = try await reader.extract(file, excluding: [], automatic: true,
                                         month: "2026-02", matching: preview.id)
            XCTFail("The replacement document must not be parsed")
        } catch PDFReadError.changed {}
    }

    func testActualPDFImportAndChangeDetection() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".pdf")
        defer { try? FileManager.default.removeItem(at: file) }
        try writePDF([example], to: file)
        let reader = PDFReader()
        let draft = try await reader.extract(file, excluding: []).statement
        XCTAssertEqual(draft.entries.map(\.cents), [-500, 110043, -1231, -10000])
        do {
            _ = try await reader.extract(file, excluding: [draft.id])
            XCTFail("Expected duplicate")
        } catch PDFReadError.duplicate {}
        try Data([1]).write(to: file)
        do {
            _ = try await reader.original(file, matching: draft.id)
            XCTFail("Changed document should not be saved")
        } catch PDFReadError.changed {}
    }

    func testPDFReaderSnapshotsRulesAndRechecksPermissionForBothPasses() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".pdf")
        defer { try? FileManager.default.removeItem(at: file) }
        try writePDF([example], to: file)
        var settings = try AIModels.available().defaults()
        settings.provider = .ollama
        settings.ollama = TaskModels(month: "local", extraction: "local", category: "local", chat: "local")
        XCTAssertNil(settings.activeProvider(mode: .enabled))
        settings.rules = [CategoryRule(contains: "cafe", category: .travel)]
        let checks = expectation(description: "Permission checked after each PDF read")
        checks.expectedFulfillmentCount = 2
        let reader = PDFReader(settings: settings) {
            checks.fulfill()
            return false
        }
        settings.rules.removeAll()
        let preview = try await reader.preview(file, excluding: [], automatic: true)
        XCTAssertEqual(preview.hint.currency, "SGD")
        let statement = try await reader.extract(file, excluding: [], automatic: true,
                                                 month: preview.hint.month, currency: "USD", matching: preview.id).statement
        await fulfillment(of: [checks], timeout: 1)
        XCTAssertEqual(statement.currency, "USD")
        XCTAssertEqual(statement.entries.first?.category, .travel)
    }
    #endif
}
