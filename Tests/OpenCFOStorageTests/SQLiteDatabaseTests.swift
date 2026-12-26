import Foundation
import OpenCFOStorage
import XCTest

final class SQLiteDatabaseTests: XCTestCase {
    func testInMemoryConnectionsAreIndependent() throws {
        let first = try SQLiteDatabase()
        let second = try SQLiteDatabase()
        try first.execute("CREATE TABLE sample (id INTEGER PRIMARY KEY)")
        try second.execute("CREATE TABLE sample (id INTEGER PRIMARY KEY)")
    }

    func testFilePersistsAcrossConnections() throws {
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString + ".sqlite")
        defer { try? FileManager.default.removeItem(at: file) }

        do {
            let database = try SQLiteDatabase(path: file.path)
            try database.execute("CREATE TABLE sample (id INTEGER PRIMARY KEY)")
            try database.execute("INSERT INTO sample VALUES (42)")
        }

        let reopened = try SQLiteDatabase(path: file.path)
        try reopened.execute("DELETE FROM sample WHERE id = 42")
        XCTAssertEqual(reopened.changedRowCount, 1)
    }

    func testInvalidStatementThrowsAndLeavesConnectionUsable() throws {
        let database = try SQLiteDatabase()
        XCTAssertThrowsError(try database.execute("INVALID SQL")) { error in
            guard let failure = error as? SQLiteError else {
                return XCTFail("Expected a SQLite error, got \(error)")
            }
            XCTAssertNotEqual(failure.code, 0)
            XCTAssertFalse(failure.description.isEmpty)
        }
        try database.execute("CREATE TABLE sample (id INTEGER PRIMARY KEY)")
    }

    func testOpeningDirectoryFails() {
        let directory = FileManager.default.temporaryDirectory
        XCTAssertThrowsError(try SQLiteDatabase(path: directory.path)) { error in
            XCTAssertTrue(error is SQLiteError)
        }
    }
}
