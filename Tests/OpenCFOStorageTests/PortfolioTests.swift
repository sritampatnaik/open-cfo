import XCTest
@testable import OpenCFOStorage

final class PortfolioTests: XCTestCase {
    func testBridgeTracksCurrentBalancesIndependentlyOfStatements() async throws {
        let store = try StatementStore()
        let initial = try await store.portfolio()
        XCTAssertEqual(initial.base, "SGD")
        XCTAssertFalse(initial.connected)
        var cash = Position(.savings, currency: "SGD")
        cash.name = "Savings"
        cash.amount = "900.55"
        _ = try await store.portfolio(.save(cash))
        var stock = Position(.stock, currency: "USD")
        stock.name = "abc"
        stock.shares = "2.5"
        let missing = try await store.portfolio(.save(stock))
        XCTAssertEqual(missing.values, [90055, nil])
        stock = missing.items[1]
        stock.amount = "40"
        _ = try await store.portfolio(.save(stock))
        let report = try await store.portfolio(.rate(currency: "USD", rate: "1.35"))
        XCTAssertEqual(report.total, 103555)
        XCTAssertEqual(report.values, [90055, 13500])
        let id = try XCTUnwrap(stock.id)
        do {
            _ = try await store.portfolio(.refresh(id))
            XCTFail("Quotes require an explicit connection")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("Connect Finnhub"))
        }
        let updated = try await store.portfolio(.remove(id))
        XCTAssertEqual(updated.total, 90055)
        let statements = try await store.all()
        XCTAssertTrue(statements.isEmpty)
    }
}
