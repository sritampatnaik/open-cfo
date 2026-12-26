import Foundation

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
        let text = " " + description.lowercased().split { !$0.isLetter && !$0.isNumber }
            .joined(separator: " ") + " "
        let rules: [(Category, [String])] = [
            (.income, ["salary", "payroll", "dividend", "interest paid"]),
            (.transfer, ["own account transfer", "internal transfer", "card payment", "payment thank you", "cc payment"]),
            (.groceries, ["groceries", "grocery", "supermarket", "fairprice", "ntuc", "cold storage", "sheng siong"]),
            (.dining, ["restaurant", "cafe", "coffee", "grabfood", "foodpanda", "deliveroo", "starbucks", "mcdonalds", "pizza"]),
            (.transport, ["grab", "gojek", "uber", "mrt", "simplygo", "bus", "taxi", "petrol", "parking"]),
            (.shopping, ["amazon", "amzn", "shopee", "lazada", "ikea", "uniqlo", "mall", "shopping"]),
            (.travel, ["hotel", "airlines", "airbnb", "flight", "agoda"]),
            (.housing, ["rent", "mortgage"]),
            (.bills, ["electricity", "utilities", "singtel", "starhub", "insurance", "internet"]),
            (.subscriptions, ["netflix", "spotify", "subscription", "icloud", "openai"]),
            (.health, ["clinic", "pharmacy", "hospital", "dental", "medical"]),
            (.entertainment, ["cinema", "movies", "concert", "theatre"])
        ]
        return rules.first { _, words in words.contains { text.contains(" \($0) ") } }?.0 ?? .other
    }
}

// Civil dates stay stable across time zone changes. Never turn a transaction
// posted on the first of a month into the previous month's last day.
public enum CivilDate {
    public static func iso(_ year: Int, _ month: Int, _ day: Int) -> String? {
        guard (1900...2199).contains(year), (1...12).contains(month), (1...31).contains(day) else { return nil }
        let calendar = Calendar(identifier: .gregorian)
        guard DateComponents(year: year, month: month, day: day).isValidDate(in: calendar) else { return nil }
        return String(format: "%04d-%02d-%02d", year, month, day)
    }

    public static func valid(_ value: String) -> Bool {
        let parts = value.split(separator: "-").compactMap { Int($0) }
        return parts.count == 3 && iso(parts[0], parts[1], parts[2]) == value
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
        self.id = UUID()
        self.date = date
        self.detail = detail
        self.cents = cents
        self.category = category ?? .suggest(for: detail)
    }

    public var valid: Bool {
        CivilDate.valid(date) && !detail.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && cents != 0 && cents.magnitude <= 99_999_999_999_999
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

    public init(id: String, filename: String, bank: String, kind: AccountKind, currency: String,
                start: String, end: String, entries: [Entry]) {
        self.id = id
        self.filename = filename
        self.bank = bank
        self.kind = kind
        self.currency = currency
        self.start = start
        self.end = end
        self.entries = entries
    }

    public var validationError: String? {
        if bank.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Enter the bank name." }
        if kind == .unknown { return "Choose a bank account or credit card." }
        if !Locale.commonISOCurrencyCodes.contains(currency) { return "Enter a currency code, e.g. SGD." }
        if !CivilDate.valid(start) || !CivilDate.valid(end) || start > end {
            return "Check the statement dates (YYYY-MM-DD)."
        }
        if entries.contains(where: { !$0.valid }) { return "Check transaction dates, descriptions and amounts." }
        return nil
    }

    /// A bank may regenerate a PDF with different metadata. Compare the
    /// multiset of postings, ignoring row order and local categorization.
    public func resembles(_ other: Statement) -> Bool {
        guard !entries.isEmpty, entries.count == other.entries.count,
              bank.lowercased() == other.bank.lowercased(), kind == other.kind, currency == other.currency,
              start == other.start, end == other.end else { return false }
        struct Posting: Hashable {
            let date: String
            let detail: String
            let cents: Int64
        }
        func counts(_ rows: [Entry]) -> [Posting: Int] {
            rows.reduce(into: [:]) { counts, row in
                counts[Posting(date: row.date, detail: row.detail.lowercased(), cents: row.cents), default: 0] += 1
            }
        }
        return counts(entries) == counts(other.entries)
    }
}

public struct MonthSummary {
    public let entries: [Entry]
    public let inflow: Decimal
    public let outflow: Decimal
    public let spending: [Category: Decimal]

    public init(_ statements: [Statement], month: String, currency: String) {
        let rows = statements.filter { $0.currency == currency }
            .flatMap(\.entries).filter { $0.month == month }.sorted { $0.date > $1.date }
        var incoming: Decimal = 0
        var outgoing: Decimal = 0
        var totals: [Category: Decimal] = [:]
        for row in rows where row.category != .transfer {
            let amount = Decimal(row.cents) / 100
            if amount > 0 {
                incoming += amount
            } else {
                outgoing -= amount
                totals[row.category, default: 0] -= amount
            }
        }
        entries = rows
        inflow = incoming
        outflow = outgoing
        spending = totals
    }
}
