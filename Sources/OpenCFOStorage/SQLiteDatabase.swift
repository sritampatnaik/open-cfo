import CSQLite
import Foundation

public struct SQLiteError: Error, CustomStringConvertible {
    public let code: Int32
    public let description: String

    fileprivate init(_ code: Int32, connection: OpaquePointer?) {
        self.code = code
        self.description = String(cString: sqlite3_errmsg(connection))
    }
}

/// A single, synchronously owned connection. No schema is installed on open.
public final class SQLiteDatabase {
    private let connection: OpaquePointer

    public init(path: String = ":memory:") throws {
        var handle: OpaquePointer?
        let result = sqlite3_open(path, &handle)
        guard result == SQLITE_OK, let handle else {
            let error = SQLiteError(result, connection: handle)
            sqlite3_close(handle)
            throw error
        }
        connection = handle
    }

    deinit {
        sqlite3_close(connection)
    }

    /// Runs fixed SQL only.
    public func execute(_ sql: StaticString) throws {
        let result = sqlite3_exec(connection, sql.description, nil, nil, nil)
        guard result == SQLITE_OK else {
            throw SQLiteError(result, connection: connection)
        }
    }

    /// Rows affected by the last INSERT, UPDATE or DELETE.
    public var changedRowCount: Int {
        Int(sqlite3_changes(connection))
    }

    /// Statements in the ledger bind opaque data and select at most one column.
    @discardableResult
    func blobs(_ sql: StaticString, _ values: [Data] = []) throws -> [Data] {
        var query: OpaquePointer?
        let prepared = sqlite3_prepare_v2(connection, sql.description, -1, &query, nil)
        guard prepared == SQLITE_OK else { throw SQLiteError(prepared, connection: connection) }
        defer { sqlite3_finalize(query) }
        for (index, data) in values.enumerated() {
            let result = data.withUnsafeBytes { bytes in
                sqlite3_bind_blob64(query, Int32(index + 1), bytes.baseAddress, UInt64(bytes.count),
                                    unsafeBitCast(-1, to: sqlite3_destructor_type.self)) // SQLITE_TRANSIENT
            }
            guard result == SQLITE_OK else { throw SQLiteError(result, connection: connection) }
        }
        var rows: [Data] = []
        while true {
            let result = sqlite3_step(query)
            switch result {
            case SQLITE_DONE: return rows
            case SQLITE_ROW:
                guard let bytes = sqlite3_column_blob(query, 0) else { throw LedgerError.missing }
                rows.append(Data(bytes: bytes, count: Int(sqlite3_column_bytes(query, 0))))
            default: throw SQLiteError(result, connection: connection)
            }
        }
    }
}
