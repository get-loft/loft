import SwiftUI

/// DESIGN.md `severity-chip` on the iPhone and the Mac: high in `{colors.bad}` (`Theme.failure`), medium in `{colors.warn}`
/// (`Theme.attention`), low neutral; always with its word, never the colour alone.
public extension FollowUps.Severity {
    /// The chip's tint; nil for low, which stays neutral.
    var tint: Color? {
        switch self {
        case .high: Theme.failure
        case .medium: Theme.attention
        case .low: nil
        }
    }

    /// The word's colour where it must read on white: the tint's ink.
    var ink: Color? {
        switch self {
        case .high: Theme.failureInk
        case .medium: Theme.attentionInk
        case .low: nil
        }
    }
}
