// swift-tools-version: 6.0
import PackageDescription

// PinkhaClayPot — the pot of the app icon, in three dimensions.
// It depends on no other Pinkha package: SettingsView lives in PinkhaCore,
// which sits under PinkhaDesignSystem, and utilities/scripts/render-clay-pot.sh
// compiles these same files on the Mac to draw the logo.
let package = Package(
    name: "PinkhaClayPot",
    platforms: [.iOS("26.0"), .macOS("14.0")],
    products: [
        .library(name: "PinkhaClayPot", targets: ["PinkhaClayPot"])
    ],
    targets: [
        .target(name: "PinkhaClayPot", path: "Sources/PinkhaClayPot")
    ]
)
