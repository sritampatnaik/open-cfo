// swift-tools-version: 5.9
import Foundation
import PackageDescription

let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
let profile = ProcessInfo.processInfo.environment["OPEN_CFO_RUST_PROFILE"] == "release" ? "release" : "debug"

let package = Package(
    name: "OpenCFO",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "OpenCFOStorage", targets: ["OpenCFOStorage"]),
        .executable(name: "OpenCFO", targets: ["OpenCFO"])
    ],
    targets: [
        .systemLibrary(name: "COpenCFO"),
        .target(name: "OpenCFOStorage", dependencies: ["COpenCFO"], linkerSettings: [
            .unsafeFlags(["-L", root.appendingPathComponent("target/\(profile)").path]),
            .linkedLibrary("open_cfo_core"),
            .linkedFramework("Security"),
            .linkedLibrary("sqlite3")
        ]),
        .executableTarget(name: "OpenCFO", dependencies: ["OpenCFOStorage"]),
        .testTarget(name: "OpenCFOStorageTests", dependencies: ["OpenCFOStorage"])
    ]
)
