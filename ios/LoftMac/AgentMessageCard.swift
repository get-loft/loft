import LoftKit
import SwiftUI

/// A message one agent sent another (`message_agent`), as a card (#1212, web `AgentMessageCard`): a head line with
/// both agents and the kind mark, the ticket it is about, then its text, cut past about 8 lines with Show all.
struct AgentMessageCard: View {
    @Environment(LoftStore.self) private var store
    let from: (id: String, name: String)
    let to: (id: String, name: String)
    let mark: AgentMessageMark?
    let ticket: String?
    let text: String
    var cancelled = false
    /// The send has no result yet: the names pulse.
    var pending = false
    /// The row around it already says who sent it and the text (the received message's VoiceOver label): only the
    /// ticket chip and Show all stay elements, so VoiceOver doesn't read the message twice.
    var spokenByRow = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        VStack(alignment: .leading, spacing: 0) {
            // The mark wraps under the names when they don't fit, then the recipient under the sender; a name is
            // never cut, a very long one wraps (#1210).
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { HStack(spacing: 8) { who(from); arrow; who(to) }.pulsing(pending); Spacer(minLength: 8); markView }
                VStack(alignment: .leading, spacing: 4) { HStack(spacing: 8) { who(from); arrow; who(to) }.pulsing(pending); markView }
                VStack(alignment: .leading, spacing: 4) {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 8) { who(from, wraps: true); arrow }
                        who(to, wraps: true)
                    }
                    .pulsing(pending)
                    markView
                }
            }
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(WebTheme.fg)
            .padding(.horizontal, 14).padding(.vertical, 8)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Message from \(from.name) to \(to.name)\(mark == .needsAction ? ", needs action" : mark == .fyi ? ", FYI" : "")")
            .accessibilityHidden(spokenByRow)
            Rectangle().fill(WebTheme.line).frame(height: 1)
            if let ticket, !cancelled {
                TicketChip(key: TicketKey(ticket)).padding(.horizontal, 14).padding(.top, 10)
            }
            CutText(text: text, cancelled: cancelled, textHidden: spokenByRow)
                .padding(.horizontal, 14).padding(.top, 10).padding(.bottom, 12)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(WebTheme.surface, in: shape)
        .overlay(shape.strokeBorder(WebTheme.line))
        .accessibilityIdentifier("agentMessageCard")
    }

    private var arrow: some View { Text("→").foregroundStyle(WebTheme.fg3).fixedSize() }

    /// An agent's sticker and name: on one line, or wrapping when `wraps` (the stacked head's last resort).
    private func who(_ p: (id: String, name: String), wraps: Bool = false) -> some View {
        HStack(alignment: .top, spacing: 6) {
            if let a = store.agent(p.id) ?? store.agents.first(where: { $0.name == p.name }) {
                AgentSticker(agent: a, size: 16)
            }
            Text(p.name).fixedSize(horizontal: !wraps, vertical: true)
        }
    }

    @ViewBuilder private var markView: some View {
        switch mark {
        case .needsAction?:
            HStack(spacing: 6) {
                Circle().frame(width: 6, height: 6)
                Text(AgentMessageMark.needsActionText)
            }
            .font(.system(size: 11, design: .monospaced))
            .foregroundStyle(Theme.accent)
            .fixedSize()
            .accessibilityIdentifier("needsActionMark")
        case .fyi?:
            Text("FYI")
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(WebTheme.fg3)
                .fixedSize()
                .help(AgentMessageMark.fyiNote(to.name))
                .accessibilityIdentifier("fyiMark")
        case nil:
            EmptyView()
        }
    }
}

/// The ticket a message is about: "issue", its number and title. It opens the issue in Loft, or on GitHub when Loft
/// doesn't list it.
private struct TicketChip: View {
    @Environment(LoftStore.self) private var store
    @Environment(MacNav.self) private var nav
    @Environment(\.openURL) private var openURL
    let key: TicketKey

    var body: some View {
        let issue = key.issue(in: store.tasks)
        let label = key.label(issue: issue)
        let chip = HStack(spacing: 6) {
            Text("issue").font(.system(size: 11, design: .monospaced)).foregroundStyle(WebTheme.fg3)
            Text(label).font(.system(size: 12)).lineLimit(1).foregroundStyle(WebTheme.fg)
        }
        .padding(.horizontal, 8).padding(.vertical, 3)
        .background(WebTheme.raised, in: Capsule())
        .overlay(Capsule().strokeBorder(WebTheme.line))
        Group {
            if let issue {
                Button { nav.open(.issue(issue.id)) } label: { chip }
            } else if let url = key.githubURL {
                Button { openURL(url) } label: { chip }
            } else {
                chip
            }
        }
        .buttonStyle(.plain)
        .help(key.raw)
        .accessibilityLabel("Issue \(label)")
        .accessibilityIdentifier("ticketChip")
    }
}

/// Markdown cut at about 8 lines with a fade and Show all. Only text clearly taller than that is cut (3 lines of
/// slack, as the web), so Show all never opens a line or two.
private struct CutText: View {
    let text: String
    let cancelled: Bool
    var textHidden = false
    @State private var all = false
    @State private var fullHeight: CGFloat = 0
    /// About 8 lines of 14pt chat text, as the web's 184px.
    private let short: CGFloat = 184

    private var cut: Bool { fullHeight > short + 60 && !all }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            MarkdownView(text)
                .accessibilityHidden(textHidden)
                .foregroundStyle(cancelled ? WebTheme.fg3 : WebTheme.fg)
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { fullHeight = $0 }
                .frame(maxHeight: cut ? short : nil, alignment: .top)
                .clipped()
                .overlay(alignment: .bottom) {
                    if cut {
                        LinearGradient(colors: [WebTheme.surface.opacity(0), WebTheme.surface], startPoint: .top, endPoint: .bottom)
                            .frame(height: 56)
                            .allowsHitTesting(false)
                    }
                }
            if cut {
                Button("Show all") { withAnimation(.snappy) { all = true } }
                    .buttonStyle(.link)
                    .font(.system(size: 12, weight: .medium))
                    .accessibilityIdentifier("showAll")
            }
        }
    }
}

/// A message this agent sent another, on its side of the chat: the card, with Delivered or queued under it.
struct SentAgentMessageRow: View {
    @Environment(LoftStore.self) private var store
    let sent: SentAgentMessage
    let agent: Agent

    var body: some View {
        let to = sent.recipient(in: store.agents)
        VStack(alignment: .leading, spacing: 4) {
            AgentMessageCard(from: (agent.id, agent.name), to: (to?.id ?? sent.to, to?.name ?? sent.to), mark: sent.mark,
                             ticket: sent.ticket, text: sent.text, pending: sent.result == nil)
            if let state = sent.state(in: store.agents) {
                let delivered = state == "Delivered"
                Label { Text(state) } icon: { if !delivered { Image(systemName: "hourglass") } }
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(delivered ? WebTheme.fg3 : Theme.attentionInk)
                    .accessibilityIdentifier("sendState")
            }
        }
    }
}

private extension View {
    /// The names' pulse while a send has no result yet: opacity only, so nothing moves.
    func pulsing(_ on: Bool) -> some View {
        phaseAnimator(on ? [1, 0.4] : [1]) { v, o in v.opacity(o) } animation: { _ in .easeInOut(duration: 0.8) }
    }
}
