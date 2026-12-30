// swift-tools-version: 6.1
import PackageDescription

let package = Package(
    name: "CallMedia",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "AudioProbe", type: .dynamic, targets: ["AudioProbe"]),
        .library(name: "CallMedia", type: .dynamic, targets: ["CallMedia"])
    ],
    traits: ["CallLab"],
    dependencies: [
        .package(url: "https://github.com/livekit/client-sdk-swift.git", exact: "2.21.0")
    ],
    targets: [
        .target(name: "TestSignals", dependencies: [
            .product(name: "LiveKit", package: "client-sdk-swift")
        ], path: "Tests/Signals"),
        .target(name: "CallMedia", dependencies: [
            .target(name: "TestSignals", condition: .when(traits: ["CallLab"])),
            .product(name: "LiveKit", package: "client-sdk-swift")
        ]),
        .target(name: "AudioProbe", dependencies: [
            "CallMedia", "TestSignals",
            .product(name: "LiveKit", package: "client-sdk-swift")
        ], path: "Tests/AudioProbe"),
        .testTarget(name: "CallMediaTests", dependencies: ["CallMedia", "TestSignals"])
    ],
    swiftLanguageModes: [.v5]
)
