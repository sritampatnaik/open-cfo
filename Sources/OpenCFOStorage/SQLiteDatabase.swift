import CSQLite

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

    /// Runs fixed SQL only. Dynamic values will require parameter binding.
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
}
