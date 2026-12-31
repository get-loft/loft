import Foundation

/// The kind mark on a message one agent sent another (#1210): Needs action when it woke the recipient to act, FYI
/// when it was delivered without waking it. Older messages have none.
public enum AgentMessageMark: Equatable, Sendable {
    case needsAction
    case fyi

    public static let needsActionText = "Needs action"

    /// What the FYI mark explains on tap (web `fyiTitle`).
    public static func fyiNote(_ agentName: String) -> String {
        "FYI: delivered without waking \(agentName). It reads this at the start of its next run."
    }

    /// From a `message_agent` call's `kind` input: "fyi", "needs_action", or anything else for none.
    public init?(kind: String?) {
        switch kind {
        case "needs_action": self = .needsAction
        case "fyi": self = .fyi
        default: return nil
        }
    }
}

extension ChatMessage {
    /// Another agent's message to this one, drawn as the agent message card: not an @-mention reply, nor a task's
    /// brief or report.
    public var isAgentMessage: Bool { role == "user" && fromAgentName != nil && !isMentionReply && taskRole == nil }

    /// Its kind mark: FYI when `meta.fyi`, Needs action when `meta.kind` says so, else none.
    public var agentMessageMark: AgentMessageMark? {
        isFYI ? .fyi : AgentMessageMark(kind: meta?["kind"]?.stringValue)
    }

    /// The ticket it is about (`meta.ticket`, a `message_ticket_key`).
    public var ticketKey: String? { TicketKey.string(meta?["ticket"]) }

    /// The iPhone chat row's VoiceOver label: who it's from (You, the agent, or the agent that sent it), an agent
    /// message's mark and ticket, then the text.
    public func rowSpoken(agentName: String, tasks: [HBTask]) -> String {
        let who = role == "user" && fromAgentName == nil ? "You" : fromAgentName ?? agentName
        let details = isAgentMessage ? agentMessageSpoken(tasks: tasks) : isFYI ? ", FYI" : ""
        return "\(who)\(details): \(displayContent)"
    }

    /// What VoiceOver says after the sender: the mark, then the ticket unless cancelled, as the card shows them
    /// (", needs action, issue #43 Implement backend endpoints"). Empty for any other message.
    public func agentMessageSpoken(tasks: [HBTask]) -> String {
        guard isAgentMessage else { return "" }
        var s = agentMessageMark == .needsAction ? ", needs action" : agentMessageMark == .fyi ? ", FYI" : ""
        if let t = ticketKey, !isCancelled {
            let key = TicketKey(t)
            s += ", issue \(key.label(issue: key.issue(in: tasks)))"
        }
        return s
    }
}

/// A ticket key as `message_agent` names it: `owner/repo#N`, `#N`, `N`, or a Loft issue id.
public struct TicketKey: Equatable, Sendable {
    public let raw: String
    /// The GitHub repo when the key names one.
    public let repo: String?
    /// The issue number, or nil for a Loft issue id.
    public let number: Int?

    public init(_ raw: String) {
        self.raw = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = self.raw.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false)
        let digits = String(parts.last ?? "")
        let owner = parts.count == 2 ? String(parts[0]) : nil
        let repoOK = owner.map { $0.isEmpty || Self.isRepo($0) } ?? true
        if !digits.isEmpty, digits.allSatisfy({ $0.isASCII && $0.isNumber }), let n = Int(digits), n >= 0, repoOK {
            number = n
            repo = owner?.isEmpty == false ? owner : nil
        } else {
            number = nil
            repo = nil
        }
    }

    /// `owner/name`, each of letters, digits, `_`, `.` or `-`.
    private static func isRepo(_ s: String) -> Bool {
        let halves = s.split(separator: "/", omittingEmptySubsequences: false)
        let ok = { (c: Character) in c.isASCII && (c.isLetter || c.isNumber || "_.-".contains(c)) }
        return halves.count == 2 && halves.allSatisfy { !$0.isEmpty && $0.allSatisfy(ok) }
    }

    /// A key from JSON: a string, or a number as an agent may send it (12).
    static func string(_ v: JSONValue?) -> String? {
        switch v {
        case .string(let s)? where !s.trimmingCharacters(in: .whitespaces).isEmpty: s
        case .number(let n)?: Int(exactly: n).map(String.init)
        default: nil
        }
    }

    /// The issue it names among Loft's: by its GitHub number (and repo when the key has one), or its id. A bare
    /// number that more than one repo has names none of them for sure.
    public func issue(in tasks: [HBTask]) -> HBTask? {
        guard let number else { return tasks.first { $0.id == raw } }
        let found = tasks.filter { t in
            t.github?.number == number && (repo == nil || t.github?.repo.lowercased() == repo?.lowercased())
        }
        return found.count == 1 ? found[0] : nil
    }

    /// The chip's text after "issue": the number and the issue's title when Loft lists it.
    public func label(issue: HBTask?) -> String {
        let num = issue?.github.map { "#\($0.number)" } ?? number.map { "#\($0)" } ?? raw
        return issue.map { "\(num) \($0.title)" } ?? num
    }

    /// The GitHub page of a key that names its repo.
    public var githubURL: URL? {
        guard let repo, let number else { return nil }
        return URL(string: "https://github.com/\(repo)/issues/\(number)")
    }
}

/// A message this agent sent another with `message_agent`, read from its tool call (web `SentToAgent`).
public struct SentAgentMessage: Hashable, Sendable {
    /// The recipient as the call named it: its id or name.
    public let to: String
    public let text: String
    public let mark: AgentMessageMark?
    /// An FYI's ticket is ignored, so it has none.
    public let ticket: String?
    /// The call's result, or nil while it's being sent.
    public let result: String?

    public static let toolName = "mcp__loft__message_agent"

    /// `use` as a sent message, with its `result`: nil for another tool, or when sending failed.
    public init?(use: ChatMessage, result: ChatMessage?) {
        guard use.kind == "tool_use", use.toolName == Self.toolName, result?.meta?["is_error"] != .bool(true) else { return nil }
        let input = use.meta?["input"]
        to = input?["agent"]?.stringValue ?? ""
        text = input?["text"]?.stringValue ?? ""
        mark = AgentMessageMark(kind: input?["kind"]?.stringValue)
        ticket = mark == .fyi ? nil : TicketKey.string(input?["ticket"])
        self.result = result?.content
    }

    /// Each sent message in `messages`, by its call's message id, with its result when it came.
    public static func all(in messages: [ChatMessage]) -> [Int64: SentAgentMessage] {
        var results: [String: ChatMessage] = [:]
        for m in messages where m.kind == "tool_result" {
            if let id = m.meta?["tool_use_id"]?.stringValue { results[id] = m }
        }
        var out: [Int64: SentAgentMessage] = [:]
        for m in messages where m.kind == "tool_use" && m.toolName == toolName {
            out[m.id] = SentAgentMessage(use: m, result: m.meta?["id"]?.stringValue.flatMap { results[$0] })
        }
        return out
    }

    /// What shows under it once the send was queued behind the recipient's run (web `sendState`): "Queued: X is
    /// busy", or "Queued: X is building #189" when it waits for that ticket, while an agent still holds the message,
    /// then "Delivered". Nil for any other result.
    public func state(in agents: [Agent]) -> String? {
        guard let result, result.hasPrefix("Queued: "), result.hasSuffix(").") else { return nil }
        let start = result.index(result.startIndex, offsetBy: 8)
        let why: Substring
        let r: Range<String.Index>
        if let busy = result.range(of: " is busy and will read it when its current run ends (message ", range: start..<result.endIndex) {
            guard busy.lowerBound > start else { return nil }
            (why, r) = (result[start..<busy.lowerBound] + " is busy", busy)
        } else if let after = result.range(of: " and reads it after that ticket (message ", range: start..<result.endIndex) {
            (why, r) = (result[start..<after.lowerBound], after)
        } else {
            return nil
        }
        guard let id = Int64(result[r.upperBound..<result.index(result.endIndex, offsetBy: -2)]) else { return nil }
        return agents.contains { $0.queuedMessages?.contains(id) == true } ? "Queued: \(why)" : "Delivered"
    }

    /// The agent it went to, by id, else by name.
    public func recipient(in agents: [Agent]) -> Agent? {
        agents.first { $0.id == to } ?? agents.first { $0.name.lowercased() == to.trimmingCharacters(in: .whitespaces).lowercased() }
    }
}
