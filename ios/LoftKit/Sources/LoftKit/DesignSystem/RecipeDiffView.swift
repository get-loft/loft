import SwiftUI

/// A change to the CI recipe in Needs you, on the iPhone and the Mac (#710): the web's `code-block` with its head
/// "<file> · diff" and every line of the diff, removed lines in `{colors.syntax-keyword}` and added ones in
/// `{colors.syntax-string}`. Whole and wrapped, never cut or scrolled sideways, like the command a permission runs:
/// Approve makes exactly this count.
public struct RecipeDiffView: View {
    let diff: NeedsYouItem.RecipeDiff
    let font: Font

    public init(_ diff: NeedsYouItem.RecipeDiff, font: Font = .footnote.monospaced()) {
        self.diff = diff
        self.font = font
    }

    /// DESIGN.md's `syntax-keyword` (#b99bff) and `syntax-string` (#5fd4b8).
    static let removed = Color(red: 0xB9 / 255, green: 0x9B / 255, blue: 0xFF / 255)
    static let added = Color(red: 0x5F / 255, green: 0xD4 / 255, blue: 0xB8 / 255)

    var shown: AttributedString {
        var out = AttributedString()
        for (i, line) in diff.lines.enumerated() {
            var a = AttributedString(i == 0 ? line.text : "\n" + line.text)
            switch line.kind {
            case .removed: a.foregroundColor = Self.removed
            case .added: a.foregroundColor = Self.added
            case .same: break
            }
            out += a
        }
        return out
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("\(diff.file) · diff").font(.caption.monospaced()).foregroundStyle(.secondary)
            Text(shown).font(font).textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(8)
        .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(diff.file) diff: \(diff.text)")
        .accessibilityIdentifier("needsYouDiff")
    }
}
