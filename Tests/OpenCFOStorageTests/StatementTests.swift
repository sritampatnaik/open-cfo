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

    func testOpenAIReviewIsSeparateFromTheLedgerAndRequiresAKey() async throws {
        let draft = try parse(example + "\n02 Jan Books 1234567890 -12.00")
        XCTAssertTrue(draft.preview.contains("Books [masked]"))
        XCTAssertFalse(draft.preview.contains("1234567890"))
        XCTAssertFalse(draft.preview.contains(draft.statement.filename))
        XCTAssertTrue(draft.statement.entries.last?.detail.contains("1234567890") == true)
        do {
            _ = try await StatementParser.analyze(approvedText: draft.preview, apiKey: "")
            XCTFail("An empty API key should be rejected before sending")
        } catch {
            XCTAssertEqual(error.localizedDescription, "Enter a valid OpenAI API key.")
        }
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
    func testActualPDFImportAndChangeDetection() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".pdf")
        defer { try? FileManager.default.removeItem(at: file) }
        var bounds = CGRect(x: 0, y: 0, width: 640, height: 840)
        let context = try XCTUnwrap(CGContext(file as CFURL, mediaBox: &bounds, nil))
        context.beginPDFPage(nil)
        let font = CTFontCreateWithName("Helvetica" as CFString, 14, nil)
        for (index, line) in example.components(separatedBy: "\n").enumerated() {
            context.textPosition = CGPoint(x: 30, y: 800 - index * 20)
            let text = NSAttributedString(string: line, attributes: [.font: font])
            CTLineDraw(CTLineCreateWithAttributedString(text), context)
        }
        context.endPDFPage()
        context.closePDF()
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
    #endif
}
