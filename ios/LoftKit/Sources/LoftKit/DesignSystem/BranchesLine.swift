import SwiftUI

/// "from → into" on an item ready to merge, in mono, as on the web. Whole: a long name wraps onto more lines, never cut or
/// hyphenated.
public struct BranchesLine: View {
    let branches: NeedsYouItem.Branches

    public init(_ branches: NeedsYouItem.Branches) { self.branches = branches }

    public var body: some View {
        Text(verbatim: "\(branches.from.breakable) → \(branches.into.breakable)")
            .monospaced()
            .lineLimit(nil)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityLabel(Text(verbatim: "\(branches.from) into \(branches.into)"))
            .accessibilityIdentifier("needsYouBranches")
    }
}

extension String {
    /// The text as drawn: it may break after any character. Left to itself the system breaks a long word with a hyphen
    /// that isn't in it.
    var breakable: String { map(String.init).joined(separator: "\u{200B}") }
}
