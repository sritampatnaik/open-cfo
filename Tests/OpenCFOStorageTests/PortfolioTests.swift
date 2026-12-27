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
        XCTAssertNil(portfolio.reports)
    }

    func testBrokerLogosAreBundledPNGs() throws {
        let saxo = try StatementStore.brokerLogo("saxo")
        let endowus = try StatementStore.brokerLogo("endowus")
        XCTAssertNotEqual(saxo, endowus)
        for data in [saxo, endowus] {
            XCTAssertTrue(data.starts(with: [137, 80, 78, 71, 13, 10, 26, 10]))
        }
    }

    func testManualCPFReplacesOneSnapshotAndUsesSGDRate() async throws {
        let store = try StatementStore()
        let initial = try await store.portfolio()
        let reports = try XCTUnwrap(initial.reports)
        XCTAssertNil(reports.cpf)
        XCTAssertTrue(reports.months.isEmpty)
        var cpf = Report.cpf(month: "2020-01")
        XCTAssertEqual(cpf.rows.map(\.name), ["Ordinary Account", "Special Account", "MediSave Account"])
        XCTAssertTrue(cpf.rows.allSatisfy { $0.included && $0.funding.isEmpty })
        cpf.rows[0].amount = "100.50"
        cpf.rows[1].amount = "20"
        cpf.rows[2].amount = "0"
        let saved = try await store.saveReport(cpf, pdf: Data())
        XCTAssertEqual(saved.total, 12050)
        XCTAssertEqual(saved.brokerTotal, 0)
        XCTAssertEqual(saved.savings, 0)
        XCTAssertTrue(saved.foreignCurrencies.isEmpty)
        let copy = try await store.report(kind: "cpf", month: cpf.month)
        XCTAssertEqual(copy.rows.map(\.amount), cpf.rows.map(\.amount))
        XCTAssertTrue(copy.filename.isEmpty && copy.digest.isEmpty)

        cpf.month = reports.current
        cpf.rows[2].amount = "9.50"
        let updated = try await store.saveReport(cpf, pdf: Data())
        XCTAssertEqual(updated.total, 13000)
        XCTAssertEqual(updated.reports?.cpf?.month, reports.current)
        let missing = try await store.portfolio(.base("USD"))
        XCTAssertEqual(missing.foreignCurrencies, ["SGD"])
        XCTAssertEqual(missing.missingValueCount, 1)
        XCTAssertNil(missing.reports?.cpf?.value)
        XCTAssertEqual(missing.total, 0)
        let converted = try await store.portfolio(.rate(currency: "SGD", rate: "0.75"))
        XCTAssertEqual(converted.reports?.cpf?.value, 9750)
        XCTAssertEqual(converted.total, 9750)
        XCTAssertEqual(converted.missingValueCount, 0)
        let removed = try await store.removeReport(kind: "cpf", month: cpf.month)
        XCTAssertNil(removed.reports?.cpf)
        XCTAssertTrue(removed.foreignCurrencies.isEmpty)
        XCTAssertEqual(removed.total, 0)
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
