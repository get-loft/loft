import Foundation

/// A Delivery as an issue page shows it (`GET /api/issues/{id}/delivery`, backend delivery.rs `delivery_json`).
/// A spec's also lists its tickets: "elsewhere" ones are being built outside it (`skipped` says why).
public struct IssueDelivery: Codable, Hashable {
    public struct Ticket: Codable, Hashable {
        public var number: Int
        public var title: String
        /// open | started | review | needs_human | closed | elsewhere
        public var state: String
        public var skipped: String
        /// The agent on it while it's started, in review, closing or needs you; nil otherwise.
        public var agentName: String? = nil
        /// Open tickets in another spec or repo it waits on (`owner/repo#n`).
        public var waitingOn: [String]? = nil
        /// Its reviewers all passed, so only its CI is left and no agent is on it, since `ciSince` (RFC 3339).
        public var waitingForCi: Bool? = nil
        public var ciSince: String? = nil
    }
    public struct Current: Codable, Hashable {
        public var number: Int
        public var title: String
    }
    /// The card's state line as the server words it: `tone` is running, ci, stalled, paused, needs_you, final or done.
    public struct StateLine: Codable, Hashable {
        public var tone: String
        public var text: String
    }

    /// planned | running | final_review | final_fixes | needs_human | stalled | paused | ready | settled | merged
    public var state: String
    /// Why it stalled: run_failed, no_call, restart or ci_missing; nil unless stalled.
    public var stallReason: String? = nil
    /// The server's state line; nil before it started, and from a backend older than `state_line`.
    public var stateLine: StateLine? = nil
    /// Pause applies: it's running (its final review and fixes included), and no ticket waits for the user.
    public var canPause: Bool? = nil
    /// Resume applies: it's stalled or paused, or a ticket or its final review waits for the user.
    public var canResume: Bool? = nil
    /// Reopen delivery applies: it's done, and tickets published into the spec since are open.
    public var canReopen: Bool? = nil
    /// A ticket, or the final review, waits for the user after too many change rounds.
    public var needsHuman: Bool? = nil
    public var started: Bool
    public var agentId: String?
    public var agentName: String?
    public var pr: Int?
    /// Its PR's Checks tab on GitHub (the spec PR, or a standalone ticket's PR); nil in a plan kept in Loft, before
    /// the PR opens or from an older backend.
    public var checksUrl: String? = nil
    /// When its earliest ticket waiting for CI started waiting (RFC 3339), a standalone ticket's included; nil when
    /// none is, or from an older backend.
    public var ciSince: String? = nil
    public var spec: Bool? = nil
    public var current: Current? = nil
    public var tickets: [Ticket]? = nil
    /// Ready tickets nobody has yet, while the Lead hands them out.
    public var waitingForLead: [Int]? = nil
    public var waitingOnYou: [Int]? = nil
    /// What the spec's tickets wait on outside it: starting it before those close leaves them waiting.
    public var waitsOn: [WaitsOn]? = nil
    /// The spec's UI grill is running on this Designer: Start delivery waits until it ends or is stopped. Only
    /// before it started; nil from an older backend.
    public var uiGrill: UIGrillRunning? = nil
    /// UI tickets that only wait for the design (the LoftFlow's Design step); nil when none does, or from an older backend.
    public var designWait: DesignWait? = nil
    /// Its Actions minutes so far; nil in a plan kept in Loft, before it started, or from an older backend.
    public var actionsMinutes: Int? = nil
    /// Its time and Change rounds; nil before it started, or from an older backend.
    public var measures: Measures? = nil

    /// A Delivery's measures (backend delivery.rs `measures_json`). `startedAt` and `elapsedSecs` are nil for one
    /// started before Loft measured them; `elapsedSecs` runs to `endedAt`, or to the read while it's `live`.
    /// `changeRounds`: all of them, its tickets' and its final review's.
    public struct Measures: Codable, Hashable {
        public var startedAt: String? = nil
        public var endedAt: String? = nil
        public var elapsedSecs: Double? = nil
        public var live: Bool? = nil
        public var changeRounds: Int

        public init(startedAt: String? = nil, endedAt: String? = nil, elapsedSecs: Double? = nil, live: Bool? = nil, changeRounds: Int) {
            self.startedAt = startedAt
            self.endedAt = endedAt
            self.elapsedSecs = elapsedSecs
            self.live = live
            self.changeRounds = changeRounds
        }
    }

    /// The card's measures line at `now`, like the web's `measuresLine` (#701): "1h 12m so far · 1 Change round ·
    /// 18 min of Actions" while it runs, "Took 3h 5m · …" once it ended. Nil for a Delivery with no measures or none
    /// from its start; a plan kept in Loft has no Actions part. While `live`, the time runs to `now`.
    public func measuresLine(now: Date = Date()) -> String? {
        guard started, let m = measures, let since = m.startedAt, let elapsed = m.elapsedSecs else { return nil }
        let at = JSONCoding.parseDate(since)
        let secs = m.live == true ? max(elapsed, at.map { now.timeIntervalSince($0) } ?? elapsed) : elapsed
        let time = Self.span(secs)
        var parts = [m.live == true ? "\(time) so far" : "Took \(time)", "\(m.changeRounds) Change round\(m.changeRounds == 1 ? "" : "s")"]
        if let minutes = actionsMinutes { parts.append("\(minutes) min of Actions") }
        return parts.joined(separator: " · ")
    }

    /// A long span of `secs` seconds, to its two largest units, like the web's `fmtSpan`: "45s", "12m", "3h 5m", "3h",
    /// "2d 4h", "2d". A negative span (clock skew) reads as "0s".
    public static func span(_ secs: Double) -> String {
        let s = Int(max(0, secs.rounded(.down)))
        let d = s / 86400, h = s % 86400 / 3600, m = s % 3600 / 60
        if d > 0 { return h > 0 ? "\(d)d \(h)h" : "\(d)d" }
        if h > 0 { return m > 0 ? "\(h)h \(m)m" : "\(h)h" }
        return m > 0 ? "\(m)m" : "\(s)s"
    }

    /// Tickets waiting for the design (`#41`, or a plan kept in Loft's titles in quotes), and the project's Designer
    /// (nil once its UI grill started, or with none). Backend delivery.rs `design_wait`, the web's DesignWait.tsx.
    public struct DesignWait: Codable, Hashable {
        public struct Designer: Codable, Hashable {
            public var agentId: String
            public var agentName: String

            public init(agentId: String, agentName: String) {
                self.agentId = agentId
                self.agentName = agentName
            }
        }
        /// Who to ask for a Designer when the team has none: the setup agent and the message asking it.
        public struct Setup: Codable, Hashable {
            public var agentId: String
            public var agentName: String
            public var message: String

            public init(agentId: String, agentName: String, message: String) {
                self.agentId = agentId
                self.agentName = agentName
                self.message = message
            }
        }
        public var tickets: [String]
        /// The same tickets by number, so a spec's ticket's own page knows it waits and skips only it; nil from an older backend.
        public var numbers: [Int]? = nil
        /// The wait is all that holds the started Delivery: its state line says "Needs you" and who waits, and the cards
        /// show the wait's buttons under it.
        public var holds: Bool? = nil
        public var designer: Designer? = nil
        /// The team has no Designer to run the UI grill: the line says so and offers asking `setup` for one in its place.
        public var noDesigner: Bool? = nil
        public var setup: Setup? = nil

        public init(tickets: [String], numbers: [Int]? = nil, holds: Bool? = nil, designer: Designer? = nil, noDesigner: Bool? = nil, setup: Setup? = nil) {
            self.tickets = tickets
            self.numbers = numbers
            self.holds = holds
            self.designer = designer
            self.noDesigner = noDesigner
            self.setup = setup
        }

        /// Who waits, like the web's `designWaiting`: how many tickets before Start delivery ("This ticket" on a
        /// standalone ticket's own card), which ones once it started.
        public static func waiting(_ tickets: [String], started: Bool, standalone: Bool = false) -> String {
            let one = tickets.count == 1
            let who = started ? (one || tickets.isEmpty ? tickets.joined() : "\(tickets.dropLast().joined(separator: ", ")) and \(tickets.last!)")
                : standalone ? "This ticket" : "\(tickets.count) ticket\(one ? "" : "s")"
            return "\(who) \(one ? "waits" : "wait") for your design approval"
        }

        /// Who waits, and that the team has no Designer when it has none: "#971 waits for your design approval".
        public func reason(started: Bool, standalone: Bool = false) -> String {
            Self.waiting(tickets, started: started, standalone: standalone) + (noDesigner == true ? ", and the team has no Designer" : "")
        }

        /// What the card says, like the web's `designWaitText`: only who waits, the buttons beside it say what comes next.
        public func text(started: Bool, standalone: Bool = false) -> String { "\(reason(started: started, standalone: standalone))." }

        /// Only ticket `number` of a spec waiting, for its own page: named as the server names it.
        public func only(_ number: Int) -> DesignWait? {
            guard let i = numbers?.firstIndex(of: number) else { return nil }
            var w = self
            w.tickets = [tickets.indices.contains(i) ? tickets[i] : "#\(number)"]
            w.numbers = [number]
            return w
        }

        /// The button beside Skip design: UI grill on the Designer (`spec` nil, as in a plan kept in Loft, offers none),
        /// its link once it started (`grillSent`: the Designer tapped, since the server then sends none), or asking the
        /// setup agent for a Designer when the team has none (its link once sent).
        public enum Offer: Hashable {
            case grill(Designer)
            case grillStarted(Designer)
            case askSetup(Setup)
            case setupSent(Setup)
        }

        public func offer(spec: Int?, grillSent: Designer?, setupSent: Bool) -> Offer? {
            if let grillSent { return .grillStarted(grillSent) }
            if noDesigner == true { return setup.map { setupSent ? .setupSent($0) : .askSetup($0) } }
            guard let designer, spec != nil else { return nil }
            return .grill(designer)
        }

        /// What UI grill says when the Designer is in another grill and nothing started.
        public static func busy(_ designer: Designer) -> String { "\(designer.agentName) is in another grill: press UI grill again once it ends." }
    }

    /// The card's design line, or nil when nothing waits for the design. A standalone ticket's own card (no `spec`)
    /// says "This ticket" before it starts.
    public var designWaitLine: String? { designWait.map { $0.text(started: started, standalone: spec != true) } }

    /// The wait is all that holds this started Delivery: the card says "Needs you" with who waits, and the buttons under it.
    public var designHolds: DesignWait? { started ? designWait.flatMap { $0.holds == true ? $0 : nil } : nil }

    /// The Designer running a spec's UI grill, and what its cards say in place of a working Start delivery.
    public struct UIGrillRunning: Codable, Hashable {
        public var agentId: String
        public var agentName: String

        public init(agentId: String, agentName: String) {
            self.agentId = agentId
            self.agentName = agentName
        }

        /// The link to the Designer's chat beside the disabled Start delivery.
        public var label: String { "UI grill in progress · open \(agentName)'s chat" }
        /// Why Start delivery is disabled.
        public var why: String { "Start delivery waits for \(agentName)'s UI grill: it starts once that grill ends or is stopped." }

        /// What holds Start delivery: the UI grill of a Delivery that hasn't started; nil when it can start.
        public static func hold(_ g: UIGrillRunning?, started: Bool) -> UIGrillRunning? { started ? nil : g }
    }

    /// What holds Start delivery on this card, or nil when it can start.
    public var uiGrillHold: UIGrillRunning? { UIGrillRunning.hold(uiGrill, started: started) }

    /// How a card's state line reads: the colour it takes.
    public enum Tone: String { case running, ci, stalled, paused, needsYou = "needs_you", final, done }

    /// The line the card shows, or nil before it started: the server's `state_line` as is (a tone this build
    /// doesn't know takes running's colour). A backend older than it sends none, so it's worded here like the web
    /// card's fallback (deliveryState.ts): waiting for the user (a ticket after too many change rounds, or the
    /// final review) wins over running.
    public var line: (tone: Tone, text: String)? { line() }

    /// The card's line at `now`: waiting for CI adds how long since the server's `ciSince` (its earliest ticket
    /// waiting, "· 6 min"), like the web's `deliveryStateLine`.
    public func line(now: Date = Date()) -> (tone: Tone, text: String)? {
        guard started else { return nil }
        if let stateLine {
            let tone = Tone(rawValue: stateLine.tone) ?? .running
            guard tone == .ci, let since = ciSince, let waited = SpecViews.waited(since: since, now: now) else { return (tone, stateLine.text) }
            return (tone, "\(stateLine.text) ·\u{a0}\(waited)")
        }
        switch state {
        case "stalled": return (.stalled, "Stalled: \(Self.stallWhy(stallReason)).")
        case "paused": return (.paused, "Paused: Loft sends no wakes until you resume it.")
        case "needs_human": return (.needsYou, "Needs you: too many rounds of changes in the final review.")
        case "final_review": return (.final, "Final review: the Code reviewer is reviewing the whole PR.")
        case "final_fixes": return (.final, "Final review: the Dev is fixing what the Code reviewer found.")
        case "ready", "settled", "merged": return (.done, "Done: every review passed.")
        default: break
        }
        if needsHuman == true { return (.needsYou, "Needs you: a ticket had too many rounds of changes.") }
        return (.running, "Running.")
    }

    /// Where the line takes the user: the Checks tab on GitHub while it waits for CI, else nowhere.
    public var lineLink: URL? {
        guard line?.tone == .ci else { return nil }
        return checksUrl.flatMap(URL.init(string:))
    }

    private static func stallWhy(_ reason: String?) -> String {
        switch reason {
        case "run_failed": "the run Loft woke for its step failed"
        case "restart": "its run was lost when Loft restarted"
        default: "the run Loft woke for its step ended without its call"
        }
    }

    /// Pause shows while it runs (final review included), Resume when it's stalled or paused or a ticket or the
    /// final review waits for the user: each only when the server says it applies, and only once it started.
    public var showsPause: Bool { started && canPause == true }
    public var showsResume: Bool { started && canResume == true }
    public var showsReopen: Bool { started && canReopen == true }

    public var ticketsDone: Int { (tickets ?? []).filter { $0.state == "closed" }.count }
    public var skippedTickets: [Ticket] { (tickets ?? []).filter { $0.state == "elsewhere" } }
    /// Every ticket with an agent on it: "#43 Backend endpoints is with Backend Agent".
    public var runningLines: [String] { (tickets ?? []).compactMap { t in t.agentName.map { "#\(t.number) \(t.title) is with \($0)" } } }

    /// The progress line once it started: who has which ticket, on which PR and, for a spec, how many are done. While
    /// it only waits for CI no agent is on it, so it names none.
    public func progressLine(issue number: Int) -> String {
        let who = agentName ?? "the team"
        let onCI = line?.tone == .ci
        if spec == true {
            // Several tickets can run at once: the card lists each with its agent under this line.
            if !runningLines.isEmpty || onCI {
                return "\(pr.map { "On spec PR #\($0). " } ?? "")\(ticketsDone) of \((tickets ?? []).count) tickets done."
            }
            let with = current.map { "#\($0.number) \($0.title) is with \(who)" } ?? "With \(who)"
            return "\(with)\(pr.map { " on spec PR #\($0)" } ?? ""). \(ticketsDone) of \((tickets ?? []).count) tickets done."
        }
        if onCI {
            return "Its reviewers passed\(pr.map { " on PR #\($0)" } ?? ""); Loft waits for its CI. #\(number) closes when the PR merges."
        }
        if agentName != nil {
            return "With \(who)\(pr.map { " on PR #\($0)" } ?? ""). Its reviewers look at it next; #\(number) closes when the PR merges."
        }
        // Only the design holds it: no agent is on it yet, and the design line says why.
        if designWait != nil { return "Started\(pr.map { " on PR #\($0)" } ?? ""). #\(number) closes when the PR merges." }
        return "Started\(pr.map { " on PR #\($0)" } ?? ""); the agent building it is gone. #\(number) closes when the PR merges."
    }
}

/// An open ticket outside a spec that one of its tickets waits on (`owner/repo#n`), and the Delivery that owns it
/// (nil when it has none). Backend delivery.rs `waits_on`.
public struct WaitsOn: Codable, Hashable {
    public struct Owner: Codable, Hashable {
        public var repo: String
        public var spec: Int
        public var started: Bool
        /// The spec's Loft issue, to start its Delivery from here.
        public var issueId: String?
    }
    public var blocker: String
    public var delivery: Owner?

    /// A spec to start first: its repo, number and Loft issue.
    public struct First: Hashable { public var repo: String; public var spec: Int; public var issueId: String }

    /// The specs to start first: each other spec that owns an open blocker and hasn't started, once (the web's
    /// `specsToStartFirst`).
    public static func specsToStartFirst(_ waits: [WaitsOn]?) -> [First] {
        var out: [First] = []
        for case let d? in (waits ?? []).map(\.delivery) where !d.started {
            if let id = d.issueId, !out.contains(where: { $0.repo == d.repo && $0.spec == d.spec }) {
                out.append(First(repo: d.repo, spec: d.spec, issueId: id))
            }
        }
        return out
    }
}

/// A Delivery card button, as its endpoint names it (`POST /api/issues/{id}/<action>-delivery`).
public enum IssueDeliveryAction: String { case start, pause, resume, reopen }

/// A Delivery card button's answer: the Delivery as the card shows it now, and what the button did.
public struct IssueDeliveryReply: Decodable {
    public var delivery: IssueDelivery
    public var message: String?

    public init(delivery: IssueDelivery, message: String?) {
        self.delivery = delivery
        self.message = message
    }

    private enum Keys: String, CodingKey { case message }
    public init(from decoder: Decoder) throws {
        delivery = try IssueDelivery(from: decoder)
        message = try decoder.container(keyedBy: Keys.self).decodeIfPresent(String.self, forKey: .message)
    }
}

extension HBTask {
    private var openOnGitHub: Bool { !state.isClosed && github?.state == "open" }

    /// A standalone ticket on GitHub (open, `ready-for-agent`, under no spec): Loft runs it as a Delivery of its
    /// own. A spec's ticket has a parent, or names its spec in the ticket template's `## Parent` section.
    public var isStandaloneTicket: Bool {
        openOnGitHub && (labels ?? []).contains("ready-for-agent") && parentId == nil
            && description.range(of: #"(?m)^## Parent\s+#\d+"#, options: .regularExpression) == nil
    }

    /// An open spec on GitHub (labelled `spec`): Loft delivers its open sub-issues from its page.
    public var isDeliverableSpec: Bool { openOnGitHub && (labels ?? []).contains { $0.lowercased() == "spec" } }

    /// The issue page shows a Delivery card: on a standalone ticket or a spec.
    public var hasDeliveryCard: Bool { isStandaloneTicket || isDeliverableSpec }
}
