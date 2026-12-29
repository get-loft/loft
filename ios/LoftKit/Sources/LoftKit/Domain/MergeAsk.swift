import Foundation

/// What Merge on a Needs you item asks before it runs, on the iPhone and the Mac: how it merges and the branch it goes
/// into, worded as the web's `mergeWords`. It keeps the item as it was on screen when Merge was pressed.
public struct MergeAsk: Equatable {
    public let item: NeedsYouItem
    public let action: NeedsYouAction
    let at: Date

    /// Nil when the item offers no Merge.
    public init?(_ item: NeedsYouItem, at: Date = Date()) {
        guard let a = item.mergeAction else { return nil }
        (self.item, action, self.at) = (item, a, at)
    }

    /// "squash", "merge" or "rebase"; nil for a plan kept in Loft, which is always a merge commit in the Dev's clone.
    private var named: String? { action.body?["method"]?.stringValue.flatMap { $0.isEmpty ? nil : $0 } }

    /// The branches here and in `message` are as drawn (`drawnBranch`): an alert would hyphenate a long one.
    public var title: String { item.branches.map { "Merge into \($0.into.drawnBranch)?" } ?? "Merge?" }
    public var confirm: String { "Confirm \(named ?? "merge")" }

    /// The two branches, then what Confirm does.
    public var message: String {
        let how = switch named ?? "merge" {
        case "squash": "Squash and merge"
        case "merge": "Create merge commit"
        case "rebase": "Rebase and merge"
        case let other: other
        }
        let what = named == nil ? "\(how), in the Dev's clone. Your copy of the project isn't touched." : "\(how), on GitHub."
        return item.branches.map { "\($0.drawn)\n\(what)" } ?? what
    }

    /// Whether the list still offers the Merge that was on screen: the same commit, method and branches.
    public func stillOffered(in items: [NeedsYouItem]) -> Bool {
        items.contains { $0.id == item.id && $0.mergeAction == action && $0.branches == item.branches }
    }

    /// Whether a press on Confirm at `now` is one of its own, not the second click of a double click on Merge.
    public func takesPress(at now: Date = Date()) -> Bool { now.timeIntervalSince(at) >= 0.5 }

    /// What's said when it changed, or left the list, before Confirm.
    public static let changed = "It changed or isn't ready to merge any more, so nothing was merged. Check it again."
}

extension NeedsYouItem {
    /// Its Merge, which asks before it runs (`MergeAsk`).
    public var mergeAction: NeedsYouAction? { actions.first { $0.kind == "merge" && $0.isRequest } }

    /// The text without the branches it starts with ("fix → main · +4 −1 in 2 files"), where a row shows them above it.
    public var textBesideBranches: String {
        guard let b = branches, text.hasPrefix("\(b.from) → \(b.into) · ") else { return text }
        return String(text.dropFirst("\(b.from) → \(b.into) · ".count))
    }
}
