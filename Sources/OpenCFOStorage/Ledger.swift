import Foundation

// SwiftUI bindings for the Rust ledger's serialized types. Domain decisions
// are made by the same core used by the Windows and Linux client.
public enum AccountKind: String, Codable, CaseIterable, Sendable {
    case unknown = "Unconfirmed"
    case debit = "Bank / debit"
    case credit = "Credit card"
}

public enum Category: String, Codable, CaseIterable, Sendable {
    case dining = "Dining", groceries = "Groceries", shopping = "Shopping"
    case transport = "Transport", travel = "Travel", housing = "Housing"
    case bills = "Bills", subscriptions = "Subscriptions", health = "Health"
    case entertainment = "Entertainment", income = "Income", transfer = "Transfer"
    case other = "Other"

    public static func suggest(for description: String) -> Category {
        (try? RustCore.call("suggest", description)) ?? .other
    }
}

public struct Entry: Codable, Identifiable, Sendable, Equatable {
    public let id: UUID
    public var date: String
    public var detail: String
    public var cents: Int64
    public var category: Category
    public var month: String { String(date.prefix(7)) }

    public init(date: String, detail: String, cents: Int64, category: Category? = nil) {
        id = UUID()
        self.date = date
        self.detail = detail
        self.cents = cents
        self.category = category ?? .suggest(for: detail)
    }

    public var valid: Bool { (try? RustCore.call("validEntry", self)) ?? false }

    public static func parseCents(_ text: String) -> Int64? {
        try? RustCore.call("parseCents", text)
    }
}

public struct Statement: Codable, Identifiable, Sendable, Equatable {
    public let id: String
    public let filename: String
    public var bank: String
    public var kind: AccountKind
    public var currency: String
    public var start: String
    public var end: String
    public var entries: [Entry]
    public var month: String { String(end.prefix(7)) }

    public mutating func assignMonth(_ month: String) throws {
        let bounds: [String] = try RustCore.call("monthBounds", month)
        guard bounds.count == 2 else { throw CoreError(errorDescription: "Choose a valid statement month.") }
        start = bounds[0]
        end = bounds[1]
    }

    public var validationError: String? {
        do { return try RustCore.call("validate", self) }
        catch { return error.localizedDescription }
    }

    public func resembles(_ other: Statement) throws -> Bool {
        try RustCore.call("resembles", [self, other])
    }

    public func cashFlow() throws -> StatementFlow {
        try RustCore.call("statementFlow", self)
    }
}

public struct StatementFlow: Decodable, Sendable {
    public enum Direction: String, Decodable, Sendable {
        case inflow, outflow, transfer, unassigned
    }

    private let inflowCents: Decimal
    private let outflowCents: Decimal
    public let directions: [Direction]
    public let transfers: Int
    public let invalidRows: Set<Int>
    public let detailsError: String?
    public let rowsError: String?
    public var inflow: Decimal { inflowCents / 100 }
    public var outflow: Decimal { outflowCents / 100 }

    private enum CodingKeys: String, CodingKey {
        case inflowCents = "inflow", outflowCents = "outflow", directions
        case transfers, invalidRows = "invalid_rows", detailsError = "details_error", rowsError = "rows_error"
    }
}

/// Shared by the editor, queue and save controls. Scrolling and filtering
/// read a snapshot; only a change to this PDF crosses the Rust bridge.
public struct StatementReview: Sendable {
    public var statement: Statement {
        didSet { flow = try? statement.cashFlow() }
    }
    public private(set) var flow: StatementFlow?

    public init(_ statement: Statement) {
        self.statement = statement
        flow = try? statement.cashFlow()
    }

    public var validationError: String? {
        guard let flow else { return "Unable to check statement totals." }
        return flow.detailsError ?? flow.rowsError
    }
}

public struct ParseResult: Decodable, Sendable {
    public let statement: Statement
    public var warnings: [String]
}

public struct MonthHint: Decodable, Sendable {
    public let month: String
    public let source: String
    public let bank: String
    public let currency: String
    public let currencyDefaulted: Bool
}

public enum StatementParser {
    public static func currencies() throws -> [String] {
        try JSONDecoder().decode([String].self, from: RustCore.raw("currencies", nil as String?))
    }

    public static func detectMonth(text: String, filename: String, automatic: Bool = false,
                                   settings: AISettings? = nil) throws -> MonthHint {
        struct Input: Encodable {
            let text, filename: String
            let automatic: Bool
            let settings: AISettings
        }
        return try RustCore.call("detectMonth", Input(text: text, filename: filename, automatic: automatic,
                                                       settings: settings ?? AIModels.available().defaults()))
    }

    public static func parse(text: String, filename: String, id: String, automatic: Bool = false,
                             month: String? = nil, currency: String? = nil, settings: AISettings? = nil) throws -> ParseResult {
        struct Input: Encodable {
            let text, filename, id: String
            let automatic: Bool
            let month, currency: String?
            let settings: AISettings
        }
        return try RustCore.call("parse", Input(text: text, filename: filename, id: id,
                                                automatic: automatic, month: month, currency: currency,
                                                settings: settings ?? AIModels.available().defaults()))
    }
}

public struct MonthSummary: Decodable, Sendable {
    public let entries: [Entry]
    public let sources: Set<String>
    public let inflow: Decimal
    public let outflow: Decimal
    public let spending: [Category: Decimal]

    public typealias Index = [String: [String: MonthSummary]]
    public static func grouped(_ statements: [Statement]) throws -> Index {
        try RustCore.call("summaries", statements)
    }

    public init() {
        entries = []
        sources = []
        inflow = 0
        outflow = 0
        spending = [:]
    }

    public init(from decoder: Decoder) throws {
        struct Cents: Decodable {
            let entries: [Entry]
            let sources: Set<String>
            let inflow: Decimal
            let outflow: Decimal
            let spending: [String: Decimal]
        }
        let snapshot = try Cents(from: decoder)
        entries = snapshot.entries
        sources = snapshot.sources
        inflow = snapshot.inflow / 100
        outflow = snapshot.outflow / 100
        var categories = [Category: Decimal]()
        for (key, cents) in snapshot.spending {
            guard let category = Category(rawValue: key) else {
                throw CoreError(errorDescription: "Unknown spending category.")
            }
            categories[category] = cents / 100
        }
        spending = categories
    }
}
