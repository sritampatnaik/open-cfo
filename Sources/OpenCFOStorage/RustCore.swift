import COpenCFO
import Foundation

public struct CoreError: LocalizedError {
    public let errorDescription: String?
}

/// All unsafe lifetimes stay here. Request buffers are borrowed by Rust for
/// one synchronous call, and replies are copied before returning to Swift.
enum RustCore {
    private struct Request<T: Encodable>: Encodable {
        let op: String
        let data: T?
    }

    private static func unpack(_ reply: CfoReply) throws -> Data {
        defer { cfo_free(reply) }
        let bytes = Data(bytes: reply.bytes, count: reply.len)
        if reply.failed { throw CoreError(errorDescription: String(decoding: bytes, as: UTF8.self)) }
        return bytes
    }

    static func open(_ path: String?) throws -> OpaquePointer {
        var handle: OpaquePointer?
        let utf8 = Array((path ?? "").utf8)
        _ = try utf8.withUnsafeBufferPointer { try unpack(cfo_open($0.baseAddress, $0.count, &handle)) }
        guard let handle else { throw CoreError(errorDescription: "Could not open the ledger.") }
        return handle
    }

    static func raw<T: Encodable>(_ op: String, _ input: T?, pdf: Data = Data(),
                                  store: OpaquePointer? = nil) throws -> Data {
        let request = try JSONEncoder().encode(Request(op: op, data: input))
        return try request.withUnsafeBytes { requestBytes in
            try pdf.withUnsafeBytes { pdfBytes in
                try unpack(cfo_call(store, requestBytes.bindMemory(to: UInt8.self).baseAddress, requestBytes.count,
                                    pdfBytes.bindMemory(to: UInt8.self).baseAddress, pdfBytes.count))
            }
        }
    }

    static func call<Input: Encodable, Output: Decodable>(_ op: String, _ input: Input) throws -> Output {
        try JSONDecoder().decode(Output.self, from: raw(op, input))
    }

    static func chat(_ input: ChatRequest, store: OpaquePointer,
                     progress: AsyncStream<String>.Continuation) throws -> Data {
        let request = try JSONEncoder().encode(input)
        // Rust only calls back inside cfo_chat. Copy the bytes before yielding;
        // neither borrowed pointer crosses the hop to the UI.
        return try withUnsafePointer(to: progress) { context in
            try request.withUnsafeBytes { bytes in
                try unpack(cfo_chat(store, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, {
                    context, bytes, count in
                    guard let context, let bytes else { return }
                    let stream = context.assumingMemoryBound(to: AsyncStream<String>.Continuation.self).pointee
                    stream.yield(String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self))
                }, context))
            }
        }
    }

    static func digest(_ data: Data) throws -> String {
        try JSONDecoder().decode(String.self, from: raw("digest", nil as String?, pdf: data))
    }
}

public enum OpenAIMode: String, Decodable, Sendable {
    case off, enabled, paused
}

public enum OpenAIChange: Sendable {
    case save(String), pause, resume, remove
}

struct ChatRequest: Encodable {
    let question: String
    let month: String
    let currency: String
    let context: String?
    let provider: String
    let model: String
    let shareSummaries: Bool

    init(question: String, month: String, currency: String, context: String?, using selection: ChatModel) {
        self.question = question
        self.month = month
        self.currency = currency
        self.context = context
        provider = selection.provider?.rawValue ?? "local"
        model = selection.model
        shareSummaries = selection.shareSummaries
    }
}

public struct ChatReply: Decodable, Sendable {
    public let text: String
    public let lines: [String]
    public let context: String?
    public let proposal: String?
}

public actor StatementStore {
    private let handle: OpaquePointer

    public init(path: String? = ":memory:") throws {
        handle = try RustCore.open(path)
    }

    public static func local() throws -> StatementStore { try StatementStore(path: nil) }

    deinit { cfo_close(handle) }

    public func aiSettings() throws -> AISettings {
        try JSONDecoder().decode(AISettings.self, from: RustCore.raw("aiSettings", nil as String?, store: handle))
    }

    public func saveAiSettings(_ settings: AISettings) throws -> AISettings {
        try JSONDecoder().decode(AISettings.self, from: RustCore.raw("saveAiSettings", settings, store: handle))
    }

    /// When supplied, the per-request progress stream finishes on success or failure.
    public func chat(question: String, month: String, currency: String, context: String? = nil,
                     using model: ChatModel, progress: AsyncStream<String>.Continuation? = nil) throws -> ChatReply {
        defer { progress?.finish() }
        let input = ChatRequest(question: question, month: month, currency: currency, context: context, using: model)
        if let progress {
            return try JSONDecoder().decode(ChatReply.self, from: RustCore.chat(input, store: handle, progress: progress))
        }
        return try JSONDecoder().decode(ChatReply.self, from: RustCore.raw("chat", input, store: handle))
    }

    public func applyChat(_ proposal: String) throws -> String {
        try JSONDecoder().decode(String.self, from: RustCore.raw("applyChat", proposal, store: handle))
    }

    public func openAIMode() throws -> OpenAIMode {
        try JSONDecoder().decode(OpenAIMode.self, from: RustCore.raw("openaiMode", nil as String?, store: handle))
    }

    public func configureOpenAI(_ change: OpenAIChange) throws -> OpenAIMode {
        let input: [String: String]
        switch change {
        case .save(let key): input = ["action": "save", "key": key]
        case .pause: input = ["action": "pause"]
        case .resume: input = ["action": "resume"]
        case .remove: input = ["action": "remove"]
        }
        return try JSONDecoder().decode(OpenAIMode.self, from: RustCore.raw("configureOpenai", input, store: handle))
    }

    public func all() throws -> [Statement] {
        try JSONDecoder().decode([Statement].self, from: RustCore.raw("all", nil as String?, store: handle))
    }

    public func insert(_ statement: Statement, pdf: Data) throws {
        _ = try RustCore.raw("insert", statement, pdf: pdf, store: handle)
    }

    public func update(_ statement: Statement) throws {
        _ = try RustCore.raw("update", statement, store: handle)
    }

    public func document(_ id: String) throws -> Data {
        try RustCore.raw("document", id, store: handle)
    }

    public func remove(_ id: String) throws {
        _ = try RustCore.raw("remove", id, store: handle)
    }

    public func broker(_ provider: String, _ change: BrokerChange) throws -> Portfolio {
        let request = BrokerRequest(provider: provider, change: change)
        return try JSONDecoder().decode(Portfolio.self, from: RustCore.raw("broker", request, store: handle))
    }

    public static func brokerLogo(_ provider: String) throws -> Data {
        try RustCore.raw("brokerLogo", provider)
    }

    public func saveReport(_ report: Report, pdf: Data) throws -> Portfolio {
        let reply = try RustCore.raw("saveReport", report, pdf: pdf, store: handle)
        return try JSONDecoder().decode(Portfolio.self, from: reply)
    }

    public func report(kind: String, month: String) throws -> Report {
        let reply = try RustCore.raw("getReport", ["kind": kind, "month": month], store: handle)
        return try JSONDecoder().decode(Report.self, from: reply)
    }

    public func reportPDF(kind: String, month: String) throws -> Data {
        try RustCore.raw("reportPdf", ["kind": kind, "month": month], store: handle)
    }

    public func removeReport(kind: String, month: String) throws -> Portfolio {
        let reply = try RustCore.raw("removeReport", ["kind": kind, "month": month], store: handle)
        return try JSONDecoder().decode(Portfolio.self, from: reply)
    }

    // Never enqueue cancellation behind the actor's synchronous browser wait.
    public static func cancelBroker() throws -> Bool {
        try JSONDecoder().decode(Bool.self, from: RustCore.raw("cancelBroker", nil as String?))
    }

    public func portfolio(_ change: PortfolioChange? = nil) throws -> Portfolio {
        struct Command<T: Encodable>: Encodable {
            let action: String
            let data: T?
        }
        func send<T: Encodable>(_ action: String, _ data: T?) throws -> Data {
            try RustCore.raw("changeWorth", Command(action: action, data: data), store: handle)
        }
        let reply: Data
        switch change {
        case nil: reply = try RustCore.raw("worth", nil as String?, store: handle)
        case .save(let item): reply = try send("save", item)
        case .remove(let id): reply = try send("remove", id)
        case .base(let code): reply = try send("base", code)
        case .rate(let code, let rate): reply = try send("rate", ["currency": code, "rate": rate])
        case .connect(let key): reply = try send("connect", key)
        case .disconnect: reply = try send("disconnect", nil as String?)
        case .refresh(let id): reply = try RustCore.raw("refreshStock", id, store: handle)
        }
        return try JSONDecoder().decode(Portfolio.self, from: reply)
    }
}
