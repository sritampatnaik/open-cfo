import Foundation

enum LedgerError: LocalizedError {
    case invalid, missing
    var errorDescription: String? {
        switch self {
        case .invalid: return "Check the statement and its transactions before saving."
        case .missing: return "The saved statement could not be found."
        }
    }
}

/// Each PDF and its ledger are inserted atomically. Reading summaries or
/// correcting a transaction does not load the original documents into memory.
public actor StatementStore {
    private let db: SQLiteDatabase

    public init(path: String = ":memory:") throws {
        let connection = try SQLiteDatabase(path: path)
        try connection.execute("""
            PRAGMA secure_delete = ON;
            CREATE TABLE IF NOT EXISTS statements (
                digest BLOB NOT NULL PRIMARY KEY,
                ledger BLOB NOT NULL,
                document BLOB NOT NULL
            );
            """)
        db = connection
    }

    public static func local() throws -> StatementStore {
        let manager = FileManager.default
        let directory = try manager.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                        appropriateFor: nil, create: true)
            .appendingPathComponent("OpenCFO", isDirectory: true)
        try manager.createDirectory(at: directory, withIntermediateDirectories: true,
                                    attributes: [.posixPermissions: 0o700])
        return try StatementStore(path: directory.appendingPathComponent("ledger.sqlite").path)
    }

    public func all() throws -> [Statement] {
        try db.blobs("SELECT ledger FROM statements ORDER BY rowid DESC").map {
            try JSONDecoder().decode(Statement.self, from: $0)
        }
    }

    public func insert(_ statement: Statement, pdf: Data) throws {
        guard statement.validationError == nil, !pdf.isEmpty, !statement.id.isEmpty else { throw LedgerError.invalid }
        try db.blobs("INSERT INTO statements (digest, ledger, document) VALUES (?, ?, ?)",
                     [Data(statement.id.utf8), JSONEncoder().encode(statement), pdf])
    }

    public func update(_ statement: Statement) throws {
        guard statement.validationError == nil else { throw LedgerError.invalid }
        try db.blobs("UPDATE statements SET ledger = ? WHERE digest = ?",
                     [JSONEncoder().encode(statement), Data(statement.id.utf8)])
        guard db.changedRowCount == 1 else { throw LedgerError.missing }
    }

    public func document(_ id: String) throws -> Data {
        guard let bytes = try db.blobs("SELECT document FROM statements WHERE digest = ?", [Data(id.utf8)]).first
        else { throw LedgerError.missing }
        return bytes
    }

    public func remove(_ id: String) throws {
        try db.blobs("DELETE FROM statements WHERE digest = ?", [Data(id.utf8)])
        guard db.changedRowCount == 1 else { throw LedgerError.missing }
    }
}
