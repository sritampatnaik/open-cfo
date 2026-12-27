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
    public let providers: [BrokerProvider]
    public let brokers: [BrokerSnapshot]
    public let stocks, savings, debts, brokerTotal, total: Int64

    // The broker already aggregates cash and positions in its reporting currency.
    public var foreignCurrencies: [String] {
        Set(items.map(\.currency) + brokers.map(\.currency)).subtracting([base]).sorted()
    }

    public var missingValueCount: Int {
        values.filter { $0 == nil }.count + brokers.filter { $0.included && $0.value == nil }.count
    }
}

public struct BrokerProvider: Decodable, Identifiable, Sendable {
    public struct SetupStep: Decodable, Sendable {
        public let title, detail: String
        public let url: URL?
    }

    public let id, name, guideUrl, redirect: String
    public let steps: [SetupStep]
}

public struct BrokerSnapshot: Decodable, Identifiable, Sendable {
    public struct Cash: Decodable, Sendable {
        public let currency: String
        public let amount: Int64
    }

    public struct Holding: Decodable, Sendable {
        public let name, quantity, currency: String
        public let profit: Int64?
    }

    public var id: String { provider }
    public let provider, currency, updated: String
    public let total: Int64
    public let included: Bool
    public let value: Int64?
    public let cash: [Cash]
    public let positions: [Holding]
}

public enum BrokerChange: Sendable {
    case connect(appKey: String), refresh, disconnect, include(Bool)
}

struct BrokerRequest: Encodable {
    let provider: String
    let action: String
    private var appKey: String?
    private var included: Bool?

    init(provider: String, change: BrokerChange) {
        self.provider = provider
        switch change {
        case .connect(let key): action = "connect"; appKey = key
        case .refresh: action = "refresh"
        case .disconnect: action = "disconnect"
        case .include(let flag): action = "include"; included = flag
        }
    }
}

public enum PortfolioChange: Sendable {
    case save(Position), remove(String), base(String), rate(currency: String, rate: String)
    case connect(String), disconnect, refresh(String)
}
