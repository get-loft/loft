import Foundation

// "Needs you" (GET /api/needs-you, contract docs/needs-you-api.md): everything waiting on you, from all agents,
// already ordered by the server (urgency, then newest). All text is plain; credentials are redacted server-side.

public struct NeedsYouList: Codable, Hashable {
    public var version: Int
    /// The whole list, and how many of it are urgent.
    public var count: Int
    public var urgent: Int
    /// What the user hasn't seen on any client (the badge), and how many of those are urgent. Older servers send none.
    public var new: Int?
    public var newUrgent: Int?
    public var generatedAt: Date?
    public var items: [NeedsYouItem]

    /// The badge: what hasn't been seen, or everything from an older server.
    public var unseen: Int { new ?? count }

    /// The card's header: how many are new, and how many in all.
    public var headline: String {
        let n = new ?? 0
        return n > 0 ? "Needs you · \(n) new of \(count)" : "Needs you · \(count)"
    }
}

public struct NeedsYouItem: Codable, Hashable, Identifiable {
    public struct AgentRef: Codable, Hashable { public var id: String; public var name: String }
    public struct Link: Codable, Hashable { public var label: String; public var url: String?; public var path: String? }

    public let id: String
    public var type: String
    /// 3 blocks an agent now · 2 waiting for your answer · 1 worth a look · 0 to review
    public var urgency: Int
    public var agent: AgentRef?
    public var taskId: String?
    public var title: String
    public var reason: String
    public var text: String
    public var createdAt: Date?
    public var ageSeconds: Int?
    public var links: [Link]?
    public var actions: [NeedsYouAction]
    /// The item's project (for a PR, its GitHub repo's name). Older servers send none.
    public var project: String?
    /// The pull request, on PR items (`pr_ready`, `pr_review`, …).
    public var pr: PullRequestRef?
    /// Seen on some client (the list was opened there, web or iPhone). Seen items stay listed, less prominent.
    public var seen: Bool?
    /// On a permission to run a command (Bash, Probe): just the command, without the agent's description. Older
    /// servers send none.
    public var command: String?
    /// With `command`, on a Bash permission: the agent's description of it, shown apart from the command.
    public var description: String?
    /// On a LoftFlow proposal: the group it's for and how many projects follow it (a group's), else none. The steps
    /// stay on the web card.
    public var loftflow: LoftFlowRef?
    /// On a Follow-up (`follow_up`): its severity, "medium" or "high" (a low one doesn't interrupt). Else none.
    public var severity: String?
    /// On a change to the CI recipe (`ci_recipe`): the recipe's file and the diff from the base branch's recipe to the
    /// branch's, whole. Older servers send none.
    public var diff: RecipeDiff?
    /// On an item ready to merge: the branch merged and the one it goes into. Older servers send none.
    public var branches: Branches?

    /// `into` is "main in api and master in web" for a plan kept in Loft over several repos.
    public struct Branches: Codable, Hashable {
        public var from: String
        public var into: String
    }

    /// A change to the CI recipe, as Needs you shows it: every line of both recipes, each starting with ` `, `-` or `+`.
    public struct RecipeDiff: Codable, Hashable {
        public var file: String
        public var text: String

        public enum Kind: Hashable { case same, removed, added }
        public struct Line: Hashable {
            public var kind: Kind
            public var text: String
        }

        /// Its lines, each with whether the branch removed it, added it, or both recipes have it. Told by the line's first
        /// scalar: a combining mark after the `+` makes one character of the two, which `hasPrefix("+")` doesn't match.
        public var lines: [Line] {
            text.split(separator: "\n", omittingEmptySubsequences: false).map { l in
                let sign = l.unicodeScalars.first
                return Line(kind: sign == "-" ? .removed : sign == "+" ? .added : .same, text: String(l))
            }
        }
    }

    /// The diff a change to the CI recipe shows above Approve, whole; nil on other items or when there's none to show.
    public var shownDiff: RecipeDiff? {
        guard type == "ci_recipe", let d = diff, !d.text.isEmpty else { return nil }
        return d
    }

    /// The severity chip that leads a Follow-up's title (DESIGN.md `severity-chip`); nil on other items.
    public var followUpSeverity: FollowUps.Severity? { severity.flatMap(FollowUps.Severity.init(rawValue:)) }

    public struct LoftFlowRef: Codable, Hashable {
        public var group: String?
        public var projects: Int?
    }

    public struct PullRequestRef: Codable, Hashable {
        /// "owner/name"
        public var repo: String?
        public var project: String?
        public var number: Int?
        public var url: String?
    }

    public var isPullRequest: Bool { pr != nil || type.hasPrefix("pr_") }
    /// A PR or a push that changes CI workflows (`pr_workflows`, `push_workflows`): shown with the warning, never folded
    /// into its project.
    public var changesWorkflows: Bool { type == "pr_workflows" || type == "push_workflows" }
    /// The warning's words: a push has no PR.
    public var workflowWarning: String { type == "push_workflows" ? WorkflowWarning.pushText : WorkflowWarning.text }

    /// A Lead's proposed LoftFlow: "Proposed by Loft Lead for loft", as the web card names both, or for a group with
    /// its reach, "Proposed by Kiln Lead for Kiln · 6 projects"; nil on other items.
    public var proposedBy: String? {
        guard type == "loftflow" else { return nil }
        let by = "Proposed by \(agent?.name ?? "the Lead")"
        if let g = loftflow?.group, !g.isEmpty {
            let n = loftflow?.projects ?? 0
            return "\(by) for \(g) · \(n) \(n == 1 ? "project" : "projects")"
        }
        guard let p = project, !p.isEmpty else { return by }
        return "\(by) for \(p)"
    }

    /// Answerable by typing (a reply, an interview answer, a task comment).
    public var answerAction: NeedsYouAction? { actions.first { $0.kind == "answer" } }
    public var openAction: NeedsYouAction? { actions.first { $0.kind == "open" } }
    public var canDismiss: Bool { actions.contains { $0.kind == "dismiss" } }
    /// The Done check: takes the item off the list (the `dismiss` action).
    public var doneAction: NeedsYouAction? { actions.first { $0.kind == "dismiss" && $0.isRequest } }

    /// An agent's questions (a `questions` request): the iPhone answers them on the card, so the server's
    /// "Answer them in the chat." isn't shown.
    public func asksQuestions(_ permissions: [PermissionRequest]) -> Bool {
        permissions.contains { "permission:\($0.id)" == id && $0.isQuestions }
    }

    /// The reason of an item whose approval is of its text, shown above that text where a row shows the text in the
    /// reason's place (the Mac list). A permission: what Loft says it asks, and for a probe or watch that Allow remembers
    /// it. A comment: where Approve posts it. A comment or a hand-off: why it offers no approval when the server couldn't
    /// show it whole. A Mac that asks to be a Helper Mac: what to compare its code with. Nil when there's no text, or nothing to say.
    public func reasonAboveText(_ permissions: [PermissionRequest]) -> String? {
        guard ["permission", "comment_approval", "handoff", "helper_mac"].contains(type), !text.isEmpty, !reason.isEmpty, !asksQuestions(permissions) else { return nil }
        return reason
    }

    /// The command a permission asks to run, as `$ command`, shown whole so you see what Allow once runs: the item's
    /// own field, or for a probe on an older server, the pending request's input.
    public func shownCommand(_ permissions: [PermissionRequest]) -> String? {
        if let c = command, !c.isEmpty { return "$ \(c)" }
        return permissions.first { "permission:\($0.id)" == id }?.probeCommand
    }

    /// A permission to run a command: the item carries `command` (Bash, Probe), or on an older server its pending
    /// request is a heartbeat probe. Never told by the title, so rewording it can't turn the check off.
    public func runsCommand(_ permissions: [PermissionRequest]) -> Bool {
        guard type == "permission" else { return false }
        return command != nil || permissions.contains { "permission:\($0.id)" == id && $0.toolName == "Probe" }
    }

    /// A row that offers an approval shows the item's `text` whole, focused or not: what Allow or Approve takes is what
    /// the row shows (the URL, the file, a tool's input, the comment to post). The server sends no approval for a text
    /// it had to cut or hide a part of (needs_you.rs `shown_whole`), so such a row stays short.
    public var approvesText: Bool { actions.contains { $0.kind == "approve" || $0.kind == "approve_always" } }

    /// The actions offered: no Allow for a command that can't be shown, so nothing runs unseen, no Always allow with no
    /// rule to show, so none is saved unseen, and no Approve for a change to the CI recipe whose diff can't be shown, so
    /// no recipe counts unseen.
    public func shownActions(_ permissions: [PermissionRequest]) -> [NeedsYouAction] {
        let actions = actions.filter { $0.kind != "approve_always" || $0.savedRule != nil }
        if type == "ci_recipe", shownDiff == nil { return actions.filter { $0.kind != "approve_recipe" } }
        guard runsCommand(permissions), shownCommand(permissions) == nil else { return actions }
        return actions.filter { $0.kind != "approve" && $0.kind != "approve_always" }
    }
}

/// Clear all (POST /api/needs-you/dismiss-all with `ids`): the items shown that offer Done go, the asks without it
/// stay. The web's `clearAll()` rule; the button is hidden when `clear` is 0. Taken when the confirm opens, so an item
/// that arrives while it's up isn't cleared.
public struct NeedsYouClearAll: Equatable {
    public static let path = "/api/needs-you/dismiss-all"
    /// The items to clear: those shown that offer Done.
    public let ids: [String]
    public let stay: Int

    public init(_ items: [NeedsYouItem]) {
        ids = items.filter(\.canDismiss).map(\.id)
        stay = items.count - ids.count
    }

    public var clear: Int { ids.count }
    /// "Clear 14", or "Clear 14 · 2 need an answer".
    public var label: String { stay > 0 ? "Clear \(clear) · \(stay) \(stay == 1 ? "needs" : "need") an answer" : "Clear \(clear)" }
    /// The confirm's question: "Clear 14 items?"
    public var question: String { "Clear \(clear) \(clear == 1 ? "item" : "items")?" }
}

/// The seen mark (POST /api/needs-you/seen), shared with the web: opening the list marks what it shows.
public enum NeedsYouSeen {
    /// The items shown that no client has seen yet: the ones to mark.
    public static func unseen(_ items: [NeedsYouItem]) -> [String] { items.filter { $0.seen != true }.map(\.id) }

    /// The items shown as new while the list is open: those unseen when they appeared stay new until it closes, even
    /// once marked; ids that left the list drop out.
    public static func fresh(after fresh: Set<String>, items: [NeedsYouItem]) -> Set<String> {
        let ids = Set(items.map(\.id))
        return fresh.intersection(ids).union(unseen(items))
    }

    /// The request body that marks `ids` seen.
    public static func body(_ ids: [String]) -> JSONValue { .object(["ids": .array(ids.map(JSONValue.string))]) }
}

public struct NeedsYouAction: Codable, Hashable {
    public struct Target: Codable, Hashable { public var screen: String?; public var agentId: String?; public var taskId: String?; public var url: String? }

    public var kind: String
    public var label: String
    public var method: String?
    public var path: String?
    public var body: JSONValue?
    public var target: Target?

    /// The text an answer starts from: what the server put in its body ("Edit and approve" on a comment), or nothing.
    public var draft: String { body?["text"]?.stringValue ?? "" }

    /// What Always allow saves: the permission rule its request sends, shown on the button as it is, so what's read is
    /// what's saved (the web's `savedRule`). Nil for any other action, and for an Always allow with no rule to show, which
    /// isn't offered.
    public var savedRule: String? {
        guard kind == "approve_always", let r = body?["rule"]?.stringValue,
              !r.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return r
    }

    /// The button's words without the rule the server ends them with, which is drawn apart, in mono.
    public var labelBeforeRule: String {
        guard let r = savedRule, label.hasSuffix(r) else { return label }
        return label.dropLast(r.count).trimmingCharacters(in: .whitespaces)
    }

    /// An HTTP action (anything but `open`).
    public var isRequest: Bool { method != nil && path != nil }

    /// What a Follow-up's action asks before it runs, as on its page and the web: Dismiss asks why (maybe nothing), Fix
    /// in this Delivery which spec (its body only names the server's first choice). Nil for an action that just runs.
    public var followUpAsk: FollowUpAsk? {
        switch kind {
        case "dismiss_follow_up": .dismiss
        case "fix_follow_up": .fix
        default: nil
        }
    }

    public enum FollowUpAsk: Equatable { case dismiss, fix }

    /// Answers an issue: the server delivers it to the issue's agent, or to `agentId` when nobody is on it.
    public var isIssueReply: Bool { kind == "answer" && path?.hasSuffix("/comments") == true }

    /// The body to send: `text` filled in for answers and retries, plus a client id for messages and comments, and on
    /// an issue with nobody on it, the agent picked to take it.
    public func body(text: String?, clientId: String, agentId: String? = nil) -> JSONValue? {
        guard case .object(var o)? = body else { return body }
        if let text, o["text"] != nil { o["text"] = .string(text) }
        if let p = path, p.contains("/messages") || p.contains("/comments") { o["client_id"] = .string(clientId) }
        if let agentId, isIssueReply { o["agent_id"] = .string(agentId) }
        return .object(o)
    }
}

/// The Needs you list as shown: PR items under a header per project, everything else as it comes. Without project
/// fields (an older server) it's the flat list.
public enum NeedsYouSection: Identifiable, Hashable {
    case item(NeedsYouItem)
    case project(name: String, items: [NeedsYouItem])

    public var id: String {
        switch self {
        case .item(let i): i.id
        case .project(let name, _): "project:\(name)"
        }
    }

    public var urgency: Int {
        switch self {
        case .item(let i): i.urgency
        case .project(_, let items): items.map(\.urgency).max() ?? 0
        }
    }

    public static func build(_ items: [NeedsYouItem]) -> [NeedsYouSection] {
        func project(_ i: NeedsYouItem) -> String? {
            guard i.isPullRequest, !i.changesWorkflows else { return nil }
            let p = (i.pr?.project ?? i.pr?.repo.map { String($0.split(separator: "/").last ?? "") } ?? i.project)?.trimmingCharacters(in: .whitespaces)
            return p?.isEmpty == false ? p : nil
        }
        var groups: [String: [NeedsYouItem]] = [:]
        var order: [(section: NeedsYouSection, index: Int)] = []
        for (n, i) in items.enumerated() {
            if let p = project(i) {
                if groups[p] == nil { order.append((.project(name: p, items: []), n)) }
                groups[p, default: []].append(i)
            } else {
                order.append((.item(i), n))
            }
        }
        let sections = order.map { e -> (section: NeedsYouSection, index: Int) in
            if case .project(let name, _) = e.section { return (.project(name: name, items: groups[name] ?? []), e.index) }
            return e
        }
        // The server's order (urgency, then newest) for items; within an urgency, projects after the items, the
        // bigger first.
        return sections.sorted { a, b in
            if a.section.urgency != b.section.urgency { return a.section.urgency > b.section.urgency }
            switch (a.section, b.section) {
            case (.item, .item): return a.index < b.index
            case (.item, .project): return true
            case (.project, .item): return false
            case (.project(let an, let ai), .project(let bn, let bi)): return ai.count != bi.count ? ai.count > bi.count : an < bn
            }
        }.map(\.section)
    }
}
