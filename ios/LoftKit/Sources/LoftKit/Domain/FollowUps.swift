import Foundation

/// What a Follow-up keeps (spec #733, backend db.rs `FollowUp`): its severity (low | medium | high), the agent that found
/// it (its id, its name then, its role on the Delivery), the ticket it was found on (0: the final review, or a plan kept
/// in Loft), the spec's Loft issue id (empty for a standalone ticket), how many times it was seen and each time after the
/// first, how it was closed, and the Lead rewriting it as a ticket after Start delivery or Fix in this Delivery.
/// Every field is optional on the wire: a hand-labelled Follow-up has none of it yet.
public struct FollowUp: Codable, Hashable {
    public var severity: String
    public var foundBy: String
    public var foundByName: String
    public var role: String
    public var ticket: Int
    public var ticketTitle: String
    public var specId: String
    public var seen: Int
    public var seenAgain: [Sighting]
    public var closed: Closed?
    public var rewrite: Rewrite?

    /// Found again: by which agent (its name then and its role), on which ticket (0: none numbered), and when.
    public struct Sighting: Codable, Hashable {
        public var by: String
        public var byName: String
        public var role: String
        public var ticket: Int
        public var at: Date?

        public init(by: String = "", byName: String = "", role: String = "", ticket: Int = 0, at: Date? = nil) {
            (self.by, self.byName, self.role, self.ticket, self.at) = (by, byName, role, ticket, at)
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            self.init(by: try c.decodeIfPresent(String.self, forKey: .by) ?? "", byName: try c.decodeIfPresent(String.self, forKey: .byName) ?? "",
                      role: try c.decodeIfPresent(String.self, forKey: .role) ?? "", ticket: try c.decodeIfPresent(Int.self, forKey: .ticket) ?? 0,
                      at: try? c.decodeIfPresent(Date.self, forKey: .at))
        }
    }

    /// How it was closed: by the user (`by` "user", with the reason they gave, maybe none), by an agent that saw it no
    /// longer happen (its id, name then and role, at `commit`), or by the Lead after Start delivery (with its `reason`).
    public struct Closed: Codable, Hashable {
        public var by: String
        public var byName: String
        public var role: String
        public var commit: String
        public var reason: String
        public var at: Date?

        public init(by: String = "", byName: String = "", role: String = "", commit: String = "", reason: String = "", at: Date? = nil) {
            (self.by, self.byName, self.role, self.commit, self.reason, self.at) = (by, byName, role, commit, reason, at)
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            func s(_ k: CodingKeys) throws -> String { try c.decodeIfPresent(String.self, forKey: k) ?? "" }
            self.init(by: try s(.by), byName: try s(.byName), role: try s(.role), commit: try s(.commit), reason: try s(.reason),
                      at: try? c.decodeIfPresent(Date.self, forKey: .at))
        }
    }

    /// The Lead the user handed it to, to rewrite it as a ticket, and when. After Fix in this Delivery, the spec it joins
    /// (`spec` 0 with Start delivery).
    public struct Rewrite: Codable, Hashable {
        public var lead: String
        public var leadName: String
        public var at: Date?
        public var spec: Int
        public var specTitle: String

        public init(lead: String = "", leadName: String = "", at: Date? = nil, spec: Int = 0, specTitle: String = "") {
            (self.lead, self.leadName, self.at, self.spec, self.specTitle) = (lead, leadName, at, spec, specTitle)
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            self.init(lead: try c.decodeIfPresent(String.self, forKey: .lead) ?? "", leadName: try c.decodeIfPresent(String.self, forKey: .leadName) ?? "",
                      at: try? c.decodeIfPresent(Date.self, forKey: .at), spec: try c.decodeIfPresent(Int.self, forKey: .spec) ?? 0,
                      specTitle: try c.decodeIfPresent(String.self, forKey: .specTitle) ?? "")
        }
    }

    public init(severity: String = "low", foundBy: String = "", foundByName: String = "", role: String = "", ticket: Int = 0, ticketTitle: String = "",
                specId: String = "", seen: Int = 1, seenAgain: [Sighting] = [], closed: Closed? = nil, rewrite: Rewrite? = nil) {
        (self.severity, self.foundBy, self.foundByName, self.role, self.ticket, self.ticketTitle) = (severity, foundBy, foundByName, role, ticket, ticketTitle)
        (self.specId, self.seen, self.seenAgain, self.closed, self.rewrite) = (specId, seen, seenAgain, closed, rewrite)
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func s(_ k: CodingKeys) throws -> String { try c.decodeIfPresent(String.self, forKey: k) ?? "" }
        self.init(severity: try s(.severity), foundBy: try s(.foundBy), foundByName: try s(.foundByName), role: try s(.role),
                  ticket: try c.decodeIfPresent(Int.self, forKey: .ticket) ?? 0, ticketTitle: try s(.ticketTitle), specId: try s(.specId),
                  seen: try c.decodeIfPresent(Int.self, forKey: .seen) ?? 0, seenAgain: try c.decodeIfPresent([Sighting].self, forKey: .seenAgain) ?? [],
                  closed: try c.decodeIfPresent(Closed.self, forKey: .closed), rewrite: try c.decodeIfPresent(Rewrite.self, forKey: .rewrite))
    }

    /// How many times agents found it, the first included.
    public var timesSeen: Int { max(seen, 1) }
}

/// A spec Fix in this Delivery offers for a Follow-up (`GET /issues/{id}/fix-choices`): its repo, number, title and spec
/// PR, where its Delivery is ("#412 · In Delivery · 3 of 5 tickets"), whether it's the one that found it, and whether
/// Loft reopens it.
public struct FixChoice: Codable, Hashable, Identifiable {
    public var repo: String
    public var spec: Int
    public var title: String
    public var pr: Int?
    public var line: String?
    public var foundIt: Bool?
    public var reopens: Bool?

    public init(repo: String, spec: Int, title: String, pr: Int? = nil, line: String? = nil, foundIt: Bool? = nil, reopens: Bool? = nil) {
        (self.repo, self.spec, self.title, self.pr, self.line, self.foundIt, self.reopens) = (repo, spec, title, pr, line, foundIt, reopens)
    }

    public var id: String { "\(repo)#\(spec)" }

    /// The dialog's option, as the mockup words it: "Offline sync (found it)", "Export to CSV · Loft reopens it".
    public var label: String {
        "\(title)\(foundIt == true ? " (found it)" : "")\(reopens == true ? " · Loft reopens it" : "")"
    }
}

/// Start delivery and Fix in this Delivery's answer: the Lead it went to, and the issue as the Lead has it now
/// (`duplicate` when it already had it).
public struct FollowUpReply: Codable, Hashable {
    public var ok: Bool?
    public var duplicate: Bool?
    public var agentId: String?
    public var agentName: String?
    public var task: HBTask
}

/// The page actions of a Follow-up, as requests: the routes the web's FollowUpPanel calls (frontend api.ts).
public enum FollowUpRequest: Equatable {
    case severity(FollowUps.Severity)
    case dismiss(reason: String)
    case reopen
    case start
    case fixChoices
    case fix(repo: String, spec: Int)

    /// Its method, path (under /api) and body for issue `id`.
    public func request(_ id: String) -> (method: String, path: String, body: JSONValue?) {
        switch self {
        case .severity(let s): ("PATCH", "/issues/\(id)", ["severity": .string(s.rawValue)])
        case .dismiss(let reason): ("POST", "/issues/\(id)/dismiss", ["reason": .string(reason)])
        case .reopen: ("PATCH", "/issues/\(id)", ["status": "inbox"])
        case .start: ("POST", "/issues/\(id)/start-delivery", nil)
        case .fixChoices: ("GET", "/issues/\(id)/fix-choices", nil)
        case .fix(let repo, let spec): ("POST", "/issues/\(id)/fix-in-delivery", ["repo": .string(repo), "spec": .number(Double(spec))])
        }
    }
}

/// The page's edits of a Follow-up, which answer with the issue as it is now: the severity, Dismiss (with the reason,
/// maybe none) and Reopen.
public enum FollowUpEdit: Equatable {
    case severity(FollowUps.Severity)
    case dismiss(reason: String)
    case reopen

    public var request: FollowUpRequest {
        switch self {
        case .severity(let s): .severity(s)
        case .dismiss(let reason): .dismiss(reason: reason)
        case .reopen: .reopen
        }
    }
}

/// What hands a Follow-up to the project's Lead, which answers with the issue as the Lead has it: Start delivery, and
/// Fix in this Delivery with the spec the user picked.
public enum FollowUpStart: Equatable {
    case start
    case fix(repo: String, spec: Int)

    public var request: FollowUpRequest {
        switch self {
        case .start: .start
        case .fix(let repo, let spec): .fix(repo: repo, spec: spec)
        }
    }
}

/// Follow-ups on the iPhone's and the Mac's Issues (spec #733, #744): the mark, the severity, who found it and where, the
/// order of their section or column, and what the page's Follow-up section says, worded like the web's (frontend
/// lib/followUps.ts and FollowUpPanel.tsx).
public enum FollowUps {
    /// The label that marks a Loft issue as a Follow-up.
    public static let label = "follow-up"

    public enum Severity: String, CaseIterable, Identifiable, Hashable {
        case low, medium, high
        public var id: String { rawValue }
        /// Always shown with the colour: a severity is never its colour alone.
        public var word: String {
            switch self {
            case .low: "Low"
            case .medium: "Medium"
            case .high: "High"
            }
        }
        var rank: Int { self == .high ? 2 : self == .medium ? 1 : 0 }
    }

    public static func isFollowUp(_ t: HBTask) -> Bool { (t.labels ?? []).contains { $0.lowercased() == label } }

    /// A Follow-up's severity: low when it has none (one labelled by hand) or an unknown one.
    public static func severity(_ t: HBTask) -> Severity { Severity(rawValue: t.followUp?.severity ?? "") ?? .low }

    /// Its labels without the Follow-up mark, which shows as its own badge.
    public static func otherLabels(_ t: HBTask) -> [String] { (t.labels ?? []).filter { $0.lowercased() != label } }

    /// The iPhone's Issues list: the other issues, and the Follow-ups in their own section, which the filter's Show
    /// Follow-ups (`show`) hides. Both keep `tasks`' order.
    public static func split(_ tasks: [HBTask], show: Bool) -> (issues: [HBTask], followUps: [HBTask]) {
        (tasks.filter { !isFollowUp($0) }, show ? tasks.filter(isFollowUp) : [])
    }

    /// When it was last seen: its last sighting, else when it was handed in.
    public static func lastSeen(_ t: HBTask) -> Date { t.followUp?.seenAgain.last?.at ?? t.createdAt }

    /// The Follow-ups section's and column's order: open first, then high, medium, low, and within each the most recently
    /// seen first.
    public static func order(_ a: HBTask, _ b: HBTask) -> Bool {
        if a.state.isClosed != b.state.isClosed { return !a.state.isClosed }
        let (ra, rb) = (severity(a).rank, severity(b).rank)
        if ra != rb { return ra > rb }
        return lastSeen(a) > lastSeen(b)
    }

    /// Who found it, as it's called now (`current`, from the agents list) or was then, else its role ("Security").
    public static func finder(_ f: FollowUp, current: String?) -> String? {
        if let current, !current.isEmpty { return current }
        if !f.foundByName.isEmpty { return f.foundByName }
        return f.role.isEmpty ? nil : Agent.roleLabel(f.role)
    }

    /// " on #416", or nothing when it was found in no numbered ticket.
    static func on(_ ticket: Int) -> String { ticket > 0 ? " on #\(ticket)" : "" }

    /// A card's line under the title: "Follow-up · Kiln Security on #416 · seen 3× · kiln" ("seen" from 2), and on the
    /// Mac its age after the project (`age`).
    public static func cardLine(_ t: HBTask, finder: String?, age: String? = nil) -> String {
        let f = t.followUp
        let found = f.flatMap { f in finder.map { "\($0)\(on(f.ticket))" } }
        let n = f?.timesSeen ?? 1
        return ["Follow-up", found, n > 1 ? "seen \(n)×" : nil, t.project.isEmpty ? nil : t.project, age]
            .compactMap { $0 }.joined(separator: " · ")
    }

    /// A Mac card's age: "40m", "2h", "1d" ("now" under a minute).
    public static func age(_ date: Date, now: Date = Date()) -> String {
        let s = AgentHeader.timeAgo(date, now: now)
        return s == "just now" ? "now" : s.replacingOccurrences(of: " ago", with: "")
    }

    /// The page's line: "Found by Kiln Security on #416 of spec Offline sync · seen 3 times, last on #419 12m ago", or
    /// "Handed in 2h ago" when it says nobody.
    public static func foundLine(_ t: HBTask, finder: String?, spec: String?, now: Date = Date()) -> String {
        guard let f = t.followUp, let finder else { return "Handed in \(AgentHeader.timeAgo(t.createdAt, now: now))" }
        var s = "Found by \(finder)\(on(f.ticket))\(spec.map { " of spec \($0)" } ?? "")"
        if f.timesSeen > 1 {
            s += " · seen \(f.timesSeen) times"
            if let last = f.seenAgain.last {
                s += ", last\(on(last.ticket))\(last.at.map { " \(AgentHeader.timeAgo($0, now: now))" } ?? "")"
            }
        }
        return s
    }

    public static let startHint = "Start delivery: the Lead checks it still happens, rewrites it as a ticket and its Delivery starts."
    public static let fixTitle = "Fix in which Delivery?"
    public static let fixMessage = "The Lead checks it still happens and adds it as one more ticket of that spec."
    public static let dismissTitle = "Dismiss this Follow-up?"
    public static let dismissMessage = "It closes as not planned and leaves Needs you. You can reopen it."
    /// Fix in this Delivery pressed when no spec of the project has its PR open any more (the web dialog's words).
    public static let noFixLeft = "No spec of this project has its PR open any more."

    /// What a Follow-up's page section shows: open (its actions), the Lead on it after Start delivery or Fix
    /// (`working`, since when), the Lead's question for the user (`asking`), or closed (how, with Reopen).
    public enum Panel: Equatable {
        case open
        case working(text: String, since: Date?)
        case asking(text: String)
        case closed(text: String)
    }

    /// The section's state for `t`. `name` gives an agent's current name by id (nil when it's gone).
    public static func panel(_ t: HBTask, name: (String) -> String?, now: Date = Date()) -> Panel {
        let f = t.followUp
        if t.state.isClosed {
            let c = f?.closed
            func who(_ id: String, _ then: String) -> String { name(id) ?? (then.isEmpty ? "An agent" : then) }
            if let c, c.by == "user" || (c.by.isEmpty && t.state == .cancelled) {
                let at = AgentHeader.timeAgo(c.at ?? t.completedAt ?? t.updatedAt, now: now)
                return .closed(text: c.reason.isEmpty ? "You dismissed it \(at)." : "You dismissed it \(at): “\(c.reason)”")
            }
            if let c, !c.commit.isEmpty {
                return .closed(text: "\(who(c.by, c.byName)) says it no longer happens, at \(c.commit.prefix(7)).")
            }
            if let c, !c.by.isEmpty, !c.reason.isEmpty { return .closed(text: "\(who(c.by, c.byName)): \(c.reason)") }
            if t.state == .cancelled { return .closed(text: "You dismissed it \(AgentHeader.timeAgo(t.completedAt ?? t.updatedAt, now: now)).") }
            return .closed(text: "Closed \(AgentHeader.timeAgo(t.completedAt ?? t.updatedAt, now: now)).")
        }
        if let r = f?.rewrite {
            let lead = name(r.lead) ?? (r.leadName.isEmpty ? "The Lead" : r.leadName)
            if t.state == .inProgress {
                let spec = r.spec > 0 ? (r.specTitle.trimmingCharacters(in: .whitespaces).isEmpty ? "spec #\(r.spec)" : r.specTitle) : nil
                return .working(text: "\(lead) is checking it still happens and \(spec.map { "adding it to \($0)" } ?? "writing the ticket")…", since: r.at)
            }
            if t.state == .blocked {
                let q = t.error.trimmingCharacters(in: .whitespacesAndNewlines)
                return .asking(text: "Needs you: \(lead) asks: \(q.isEmpty ? "it needs your answer." : q)")
            }
        }
        return .open
    }

    /// The Needs you item of the Lead's question, to open and ring.
    public static func answerItem(_ t: HBTask) -> String { "task:\(t.id):blocked" }
}
