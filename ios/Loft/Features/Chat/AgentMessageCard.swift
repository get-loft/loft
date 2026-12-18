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

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            head
            Divider()
            // The chip's 44pt touch area spaces it from the divider and the text. In front of the text, whose
            // selection takes taps a little above it (#1222).
            if let ticket, !cancelled {
                TicketChip(key: TicketKey(ticket)).padding(.horizontal, 14).zIndex(1)
            }
            CutText(text: text)
                .foregroundStyle(cancelled ? .secondary : .primary)
                .padding(.horizontal, 14).padding(.top, ticket != nil && !cancelled ? 0 : 10).padding(.bottom, 12)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.card, in: RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Theme.radius, style: .continuous).strokeBorder(Color.secondary.opacity(0.18)))
        .accessibilityIdentifier("agentMessageCard")
    }

    /// Both agents, then the mark at the right. When they don't fit the mark wraps under the names, then the
    /// recipient under the sender; a name is never cut, a very long one wraps (#1210). One line is 44pt tall, the
    /// FYI mark's touch area.
    private var head: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { HStack(spacing: 6) { who(from); arrow; who(to) }.pulsing(pending); Spacer(minLength: 8); markView }
                .frame(minHeight: 44)
            VStack(alignment: .leading, spacing: 4) { HStack(spacing: 6) { who(from); arrow; who(to) }.pulsing(pending); markView }
                .padding(.vertical, 8)
            VStack(alignment: .leading, spacing: 4) {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) { who(from, wraps: true); arrow }
                    who(to, wraps: true)
                }
                .pulsing(pending)
                markView
            }
            .padding(.vertical, 8)
        }
        .font(.footnote.weight(.medium))
        .padding(.horizontal, 14)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Message from \(from.name) to \(to.name)\(mark == .needsAction ? ", needs action" : mark == .fyi ? ", FYI" : "")")
        .accessibilityHint(mark == .fyi ? AgentMessageMark.fyiNote(to.name) : "")
    }

    /// Never squeezed away when the line is just tight enough: the layout that doesn't fit is then skipped.
    private var arrow: some View { Text("→").foregroundStyle(.tertiary).fixedSize() }

    /// An agent's sticker and name: on one line, or wrapping when `wraps` (the stacked head's last resort).
    private func who(_ p: (id: String, name: String), wraps: Bool = false) -> some View {
        HStack(alignment: .top, spacing: 5) {
            AgentAvatar(name: p.name, id: p.id, size: 18)
            Text(p.name).fixedSize(horizontal: !wraps, vertical: true)
        }
    }

    @ViewBuilder private var markView: some View {
        switch mark {
        case .needsAction?:
            HStack(spacing: 5) {
                Circle().frame(width: 6, height: 6)
                Text(AgentMessageMark.needsActionText)
            }
            .font(.caption.monospaced())
            .foregroundStyle(Theme.accent)
            .fixedSize()
            .accessibilityIdentifier("needsActionMark")
        case .fyi?:
            FyiMark(note: AgentMessageMark.fyiNote(to.name))
        case nil:
            EmptyView()
        }
    }
}

/// The quiet FYI mark: a tap shows what it means.
private struct FyiMark: View {
    let note: String
    @State private var open = false

    var body: some View {
        Button { open = true } label: { Text("FYI").fixedSize().tapArea() }
            .font(.caption.monospaced())
            .foregroundStyle(.secondary)
            .buttonStyle(.plain)
            .popover(isPresented: $open) {
                // A set width lets the note take the height it needs at any text size.
                Text(note).font(.footnote).frame(width: 260, alignment: .leading).fixedSize(horizontal: false, vertical: true).padding(14)
                    .presentationCompactAdaptation(.popover)
            }
            .accessibilityHint(note)
            .accessibilityIdentifier("fyiMark")
    }
}

/// The ticket a message is about: "issue", its number and title. It opens the issue in Loft, or on GitHub when Loft
/// doesn't list it.
private struct TicketChip: View {
    @Environment(LoftStore.self) private var store
    let key: TicketKey

    var body: some View {
        let issue = key.issue(in: store.tasks)
        let label = key.label(issue: issue)
        let chip = HStack(spacing: 6) {
            Text("issue").font(.caption.monospaced()).foregroundStyle(.secondary)
            Text(label).font(.caption).lineLimit(1)
        }
        .padding(.horizontal, 8).padding(.vertical, 4)
        .background(Color.secondary.opacity(0.12), in: Capsule())
        .tapArea()
        Group {
            if let issue {
                NavigationLink(value: TaskRoute(id: issue.id)) { chip }
            } else if let url = key.githubURL {
                Link(destination: url) { chip }
            } else {
                chip
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
        .accessibilityLabel("Issue \(label)")
        .accessibilityIdentifier("ticketChip")
    }
}

/// Markdown text cut at about 8 lines with a fade and Show all. Only text clearly taller than that is cut (3 lines
/// of slack, as the web), so Show all never opens a line or two.
private struct CutText: View {
    let text: String
    @State private var all = false
    @State private var fullHeight: CGFloat = 0
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 22

    private var long: Bool { fullHeight > lineHeight * 11 }
    private var cut: Bool { long && !all }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(Markdown.render(text))
                .font(.body)
                .lineLimit(cut ? 8 : nil)
                .textSelection(.enabled)
                .background(alignment: .topLeading) {
                    // The whole text, unseen, to know whether it is long.
                    Text(Markdown.render(text)).font(.body).fixedSize(horizontal: false, vertical: true).hidden()
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { fullHeight = $0 }
                }
                .overlay(alignment: .bottom) {
                    if cut {
                        LinearGradient(colors: [Theme.card.opacity(0), Theme.card], startPoint: .top, endPoint: .bottom)
                            .frame(height: lineHeight * 2)
                            .allowsHitTesting(false)
                    }
                }
            if cut {
                Button { withAnimation(.snappy) { all = true } } label: { Text("Show all").tapArea() }
                    .font(.caption.weight(.semibold))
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
                    .font(.caption2)
                    .foregroundStyle(delivered ? AnyShapeStyle(.tertiary) : AnyShapeStyle(Theme.attentionInk))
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

    /// A button label grown to a 44pt tall touch area (the card's spacing around it is taken from that).
    func tapArea() -> some View {
        frame(minHeight: 44).contentShape(Rectangle())
    }
}
