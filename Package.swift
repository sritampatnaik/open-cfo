// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "OpenCFO",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "OpenCFOStorage", targets: ["OpenCFOStorage"])
    ],
    targets: [
        .systemLibrary(name: "CSQLite", pkgConfig: "sqlite3", providers: [.apt(["libsqlite3-dev"])]),
        .target(name: "OpenCFOStorage", dependencies: ["CSQLite"]),
        .testTarget(name: "OpenCFOStorageTests", dependencies: ["OpenCFOStorage"])
    ]
)

// Keep the storage tests runnable on hosts without the macOS SDK.
#if os(macOS)
package.products.append(.executable(name: "OpenCFO", targets: ["OpenCFO"]))
package.targets.append(.executableTarget(name: "OpenCFO", dependencies: ["OpenCFOStorage"]))
#endif
