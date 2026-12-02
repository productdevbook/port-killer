import SwiftUI
import AppKit

/// Semantic color tokens. Views should reference these roles rather than raw
/// `.green`/`.red`/`Color(nsColor:)` literals so the palette can change in one place.
///
/// Values come from the v4 design tokens (light / dark); each role follows the
/// system appearance through a dynamic `NSColor`.
///
/// Process-type colors stay in `ProcessType+Color`, and tunnel-status colors in
/// `TunnelStatus+UI`; both map onto the same palette as below.
enum Theme {
    enum Colors {
        // MARK: Status (always paired with a word or the row's text, never color alone)

        /// Active / running / connected / success.
        static let statusSuccess = dynamic(light: 0x22C55E, dark: 0x4ADE80)
        /// Error / failed / denied.
        static let statusError = dynamic(light: 0xDC2626, dark: 0xFF9A9A)
        /// Transitional or warning: starting / stopping / connecting.
        static let statusWarning = dynamic(light: 0xF59E0B, dark: 0xFBBF24)
        /// Idle / stopped / inactive.
        static let statusIdle = dynamic(light: 0xA1A1AA, dark: 0xA1A1AA)

        // MARK: Roles

        /// Brand coral: the primary button fill.
        static let brand = dynamic(light: 0xFF6B6B, dark: 0xFF6B6B)
        /// Text on a brand fill.
        static let onBrand = dynamic(light: 0x18181B, dark: 0x18181B)
        /// Primary text.
        static let ink = dynamic(light: 0x18181B, dark: 0xF4F4F5)
        /// Text on an ink fill (the strong button).
        static let onInk = dynamic(light: 0xFFFFFF, dark: 0x18181B)
        /// Secondary text.
        static let muted = dynamic(light: 0x52525B, dark: 0xA1A1AA)
        /// Destructive actions (kill, remove).
        static let danger = dynamic(light: 0xDC2626, dark: 0xFF9A9A)
        /// Destructive button fill and text.
        static let dangerFill = dynamic(light: 0xFDECEC, dark: 0xFF6B6B, darkAlpha: 0.16)
        static let dangerText = dynamic(light: 0x9F1F1F, dark: 0xFF9A9A)
        /// Favorite / highlight.
        static let favorite = dynamic(light: 0xF59E0B, dark: 0xFBBF24)
        /// Links and interactive URLs.
        static let link = dynamic(light: 0x1D5FD1, dark: 0x8AB8FF)
        /// Informational accents (hints, mapping arrows, neutral icons that need color).
        static let info = link
        /// Watched ports (eye icon, badges).
        static let watched = link
        /// Sponsors (heart).
        static let sponsor = Color.pink
        /// Neutral, de-emphasized fills and icons.
        static let neutral = dynamic(light: 0xA1A1AA, dark: 0x8E8E96)

        // MARK: Surfaces

        /// Window background.
        static let surfaceWindow = dynamic(light: 0xF7F7F5, dark: 0x18181B)
        /// Navigation column.
        static let sidebar = dynamic(light: 0xEFEFEC, dark: 0x1F1F23)
        /// Selected navigation row.
        static let sidebarSelected = dynamic(light: 0xE2E2DE, dark: 0x2E2E33)
        /// Cards, panels, inspector.
        static let surfaceCard = dynamic(light: 0xFFFFFF, dark: 0x202024)
        /// Chips, inset stats, search fields, log areas.
        static let surfaceField = dynamic(light: 0xF1F1EE, dark: 0x2A2A2E)
        /// Table header strip.
        static let tableHeader = dynamic(light: 0xFAFAF8, dark: 0x202024)
        /// Card borders.
        static let border = dynamic(light: 0xE4E4E1, dark: 0x3A3A40)
        /// Row dividers inside a card.
        static let divider = dynamic(light: 0xF3F3F0, dark: 0xFFFFFF, darkAlpha: 0.05)
        /// Row tint for the selected / attention row.
        static let rowAccent = dynamic(light: 0xFFF5F5, dark: 0xFF6B6B, darkAlpha: 0.08)

        // MARK: Route chips

        static let chipLocal = ChipColors(bg: surfaceField, fg: dynamic(light: 0x3F3F46, dark: 0xD4D4D8))
        static let chipPublic = ChipColors(
            bg: dynamic(light: 0xFDECEC, dark: 0xFF6B6B, darkAlpha: 0.14),
            fg: dynamic(light: 0x9F1F1F, dark: 0xFF9A9A))
        static let chipTailnet = ChipColors(
            bg: dynamic(light: 0xE8F0FD, dark: 0x8AB8FF, darkAlpha: 0.14),
            fg: dynamic(light: 0x1D4ED8, dark: 0x8AB8FF))
        static let chipCluster = ChipColors(
            bg: dynamic(light: 0xF1ECFD, dark: 0xA78BFA, darkAlpha: 0.16),
            fg: dynamic(light: 0x5B21B6, dark: 0xC4B5FD))

        // MARK: Activity kind badges

        static let kindOpen = ChipColors(
            bg: dynamic(light: 0xE7F6EC, dark: 0x4ADE80, darkAlpha: 0.14),
            fg: dynamic(light: 0x166534, dark: 0x4ADE80))
        static let kindClose = chipLocal
        static let kindCrash = chipPublic
        static let kindRule = chipCluster
        static let kindRoute = chipTailnet
        static let kindClash = ChipColors(
            bg: dynamic(light: 0xFEF3C7, dark: 0xFBBF24, darkAlpha: 0.14),
            fg: dynamic(light: 0x92400E, dark: 0xFBBF24))

        // MARK: Automation labels

        static let ruleWhen = dynamic(light: 0x1D4ED8, dark: 0x8AB8FF)
        static let ruleIf = dynamic(light: 0x7C3AED, dark: 0xC4B5FD)
        static let ruleThen = dynamic(light: 0xB42318, dark: 0xFF9A9A)

        // MARK: Interaction overlays

        /// Subtle hover tint over a row/card.
        static let hover = Color.primary.opacity(0.05)
        /// Selected-row tint.
        static let selected = Color.primary.opacity(0.1)

        // MARK: Helpers

        /// A color that resolves to `light` or `dark` hex with the system appearance.
        static func dynamic(light: UInt32, dark: UInt32, darkAlpha: CGFloat = 1) -> Color {
            Color(nsColor: NSColor(name: nil) { appearance in
                let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
                return NSColor(hex: isDark ? dark : light, alpha: isDark ? darkAlpha : 1)
            })
        }
    }
}

/// Background and foreground of a chip or badge.
struct ChipColors {
    let bg: Color
    let fg: Color
}

extension NSColor {
    convenience init(hex: UInt32, alpha: CGFloat = 1) {
        self.init(
            srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: alpha)
    }
}
