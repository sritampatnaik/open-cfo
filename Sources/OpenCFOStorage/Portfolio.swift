import Foundation

public struct Position: Codable, Identifiable, Sendable {
    public enum Kind: String, Codable, CaseIterable, Sendable {
        case stock = "Stock", savings = "Savings", debt = "Debt"
    }

    public let id: String?
    public let kind: Kind
    public var currency: String
    public var name = ""
    public var shares = ""
    public var amount = ""
    public var updated = ""

    public init(_ kind: Kind, currency: String) {
        id = nil
        self.kind = kind
        self.currency = currency
    }
}

public struct Portfolio: Decodable, Sendable {
    public let base: String
    public let rates: [String: String]
    public let items: [Position]
    public let connected: Bool
    public let values: [Int64?]
    public let stocks, savings, debts, total: Int64
}

public enum PortfolioChange: Sendable {
    case save(Position), remove(String), base(String), rate(currency: String, rate: String)
    case connect(String), disconnect, refresh(String)
}
