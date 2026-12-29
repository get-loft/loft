import SwiftUI

/// Always allow's label on a Needs you item: the words, then the rule the tap saves, in mono, as on the web. One text, so
/// VoiceOver reads both with the button, and a long rule wraps onto more lines, never cut or hyphenated.
public struct SavedRuleLabel: View {
    let words: String
    let rule: String

    /// Nil when the action saves no rule.
    public init?(_ action: NeedsYouAction) {
        guard let rule = action.savedRule else { return nil }
        self.rule = rule
        words = action.labelBeforeRule
    }

    /// The rule as drawn: it may break after any character. Left to itself the system breaks a long word with a hyphen
    /// that isn't in the rule.
    var drawn: String { rule.map(String.init).joined(separator: "\u{200B}") }

    public var body: some View {
        Text("\(words) \(Text(verbatim: drawn).monospaced())")
            .accessibilityLabel(Text(verbatim: "\(words) \(rule)"))
            .lineLimit(nil)
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
    }
}
