/**
 * ProcessType+Color.swift
 * PortKiller
 *
 * Provides color representation for process types in the UI.
 */

import SwiftUI

extension ProcessType {
    /// Color associated with this process type for UI display
    var color: Color {
        switch self {
        case .webServer: return Theme.Colors.link
        case .database: return Theme.Colors.chipCluster.fg
        case .development: return Theme.Colors.statusWarning
        case .system: return Theme.Colors.neutral
        case .other: return .secondary
        }
    }
}
