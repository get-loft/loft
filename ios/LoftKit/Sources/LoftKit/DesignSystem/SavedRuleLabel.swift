import SwiftUI

/// Always allow's label on a Needs you item and on the card of a permission an agent asked for: the words, then the rule the tap saves, in mono, as on the web. One text, so
/// VoiceOver reads both with the button, and a long rule wraps onto more lines, never cut or hyphenated.
public struct SavedRuleLabel: View {
    let words: String
    let rule: String

    public init(words: String, rule: String) {
        self.words = words
        self.rule = rule
    }

    /// Nil when the action saves no rule.
    public init?(_ action: NeedsYouAction) {
        guard let rule = action.savedRule else { return nil }
        self.rule = rule
        words = action.labelBeforeRule
    }

    /// The rule as drawn: a long word of it may break after any character.
    var drawn: String { rule.breakableInLongWords }

    public var body: some View {
        Text("\(words) \(Text(verbatim: drawn).monospaced())")
            .accessibilityLabel(Text(verbatim: "\(words) \(rule)"))
            .lineLimit(nil)
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
    }
}
