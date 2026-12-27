import XCTest
@testable import OpenCFOStorage

final class PortfolioTests: XCTestCase {
    func testBrokerBridgeDiscoversSetupWithoutSigningIn() async throws {
        let store = try StatementStore()
        let portfolio = try await store.portfolio()
        let saxo = try XCTUnwrap(portfolio.providers.first { $0.id == "saxo" })
        XCTAssertEqual(saxo.redirect, "http://127.0.0.1/opencfo/callback")
        XCTAssertEqual(saxo.steps.map { $0.url?.absoluteString }, [
            "https://www.developer.saxo/accounts/sim/signup",
            "https://www.developer.saxo/openapi/appmanagement#/",
            nil
        ])
        XCTAssertTrue(saxo.steps.first?.detail.contains("SIM") == true)
        XCTAssertTrue(saxo.steps.last?.title.contains("PKCE") == true)
        XCTAssertTrue(saxo.guideUrl.hasPrefix("https://www.developer.saxo/openapi/learn/"))
        XCTAssertTrue(portfolio.brokers.isEmpty)
        XCTAssertEqual(portfolio.brokerTotal, 0)
        XCTAssertFalse(try StatementStore.cancelBroker())
        do {
            _ = try await store.broker(saxo.id, .refresh)
            XCTFail("Refresh must require an existing connection")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("Connect this brokerage"))
        }
    }

    func testBrokerRequestsOnlySendFieldsForTheirAction() throws {
        let cases: [(BrokerChange, String)] = [
            (.connect(appKey: "test"), #"{"action":"connect","appKey":"test","provider":"saxo"}"#),
            (.refresh, #"{"action":"refresh","provider":"saxo"}"#),
            (.include(false), #"{"action":"include","included":false,"provider":"saxo"}"#),
            (.disconnect, #"{"action":"disconnect","provider":"saxo"}"#)
        ]
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        for (change, expected) in cases {
            let request = BrokerRequest(provider: "saxo", change: change)
            XCTAssertEqual(String(decoding: try encoder.encode(request), as: UTF8.self), expected)
        }
    }

    func testBrokerBalancesUseAggregateCurrencyAndDistinguishMissingRatesFromExclusions() throws {
        let json = """
        {
          "base":"SGD","rates":{"USD":"1.35"},"items":[],"connected":false,"values":[],
          "stocks":0,"savings":0,"debts":0,"total":13500,"brokerTotal":13500,"providers":[],
          "brokers":[
            {"provider":"saxo","currency":"USD","total":10000,"updated":"today","included":true,"value":13500,
             "cash":[{"currency":"GBP","amount":-320}],
             "positions":[{"name":"ABC","quantity":"2.75","currency":"CAD","profit":-425},
                          {"name":"DEF","quantity":"12","currency":"USD","profit":null}]},
            {"provider":"missing","currency":"EUR","total":900,"updated":"today","included":true,
             "value":null,"cash":[],"positions":[]},
            {"provider":"excluded","currency":"USD","total":400,"updated":"today","included":false,
             "value":null,"cash":[],"positions":[]}
          ]
        }
        """
        let portfolio = try JSONDecoder().decode(Portfolio.self, from: Data(json.utf8))
        let snapshot = try XCTUnwrap(portfolio.brokers.first)
        XCTAssertEqual(snapshot.value, portfolio.brokerTotal)
        XCTAssertEqual(snapshot.cash.first?.amount, -320)
        XCTAssertEqual(snapshot.positions.map(\.quantity), ["2.75", "12"])
        XCTAssertEqual(snapshot.positions.map(\.profit), [-425, nil])
        XCTAssertEqual(portfolio.foreignCurrencies, ["EUR", "USD"])
        XCTAssertEqual(portfolio.missingValueCount, 1)
    }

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
