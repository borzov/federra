// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "CallMedia",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "AudioProbe", type: .dynamic, targets: ["AudioProbe"]),
        .library(name: "CallMedia", type: .dynamic, targets: ["CallMedia"])
    ],
    dependencies: [
        .package(url: "https://github.com/livekit/client-sdk-swift.git", exact: "2.21.0")
    ],
    targets: [
        .target(name: "CallMedia", dependencies: [
            .product(name: "LiveKit", package: "client-sdk-swift")
        ]),
        .target(name: "AudioProbe", dependencies: [
            "CallMedia",
            .product(name: "LiveKit", package: "client-sdk-swift")
        ], path: "Tests/AudioProbe"),
        .testTarget(name: "CallMediaTests", dependencies: ["CallMedia"])
    ]
)
