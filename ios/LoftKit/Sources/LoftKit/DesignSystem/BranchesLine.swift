import SwiftUI

/// "from → into" on an item ready to merge, in mono, as on the web: on one line when it fits, else the arrow goes to the
/// next line with the branch it points to. Whole: a long name wraps onto more lines, never cut or hyphenated.
public struct BranchesLine: View {
    let branches: NeedsYouItem.Branches

    public init(_ branches: NeedsYouItem.Branches) { self.branches = branches }

    public var body: some View {
        ViewThatFits(in: .horizontal) {
            Text(verbatim: branches.drawn).lineLimit(1)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: branches.from.drawnBranch)
                Text(verbatim: "\u{200E}→ \(branches.into.drawnBranch)")
            }
            .lineLimit(nil)
            .fixedSize(horizontal: false, vertical: true)
        }
        .monospaced()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "\(branches.from) into \(branches.into)"))
        .accessibilityIdentifier("needsYouBranches")
    }
}

extension NeedsYouItem.Branches {
    /// "from → into" as drawn, always in that order (`drawnBranch`).
    var drawn: String { "\u{200E}\(from.drawnBranch) → \(into.drawnBranch)" }
}

extension String {
    /// The text as drawn: it may break after any character. Left to itself the system breaks a long word with a hyphen
    /// that isn't in it.
    var breakable: String { map(String.init).joined(separator: "\u{200B}") }

    /// A branch's name as drawn: only a long word of it may break inside, so "main in api and master in web" breaks at its
    /// spaces. Set apart from the text around it (U+2066 to U+2069), left to right: a name in a right-to-left script would
    /// otherwise swap "from → into".
    var drawnBranch: String {
        "\u{2066}\(breakableInLongWords)\u{2069}"
    }

    /// The text as drawn, when only a long word of it may break inside: `Bash(npm *)` breaks at its space.
    var breakableInLongWords: String {
        split(separator: " ", omittingEmptySubsequences: false).map { $0.count > 10 ? String($0).breakable : String($0) }.joined(separator: " ")
    }
}
