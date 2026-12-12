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
            if let ticket, !cancelled {
                TicketChip(key: TicketKey(ticket))
                    .padding(.horizontal, 14).padding(.top, 10)
            }
            CutText(text: text)
                .foregroundStyle(cancelled ? .secondary : .primary)
                .padding(.horizontal, 14).padding(.top, 10).padding(.bottom, 12)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.card, in: RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Theme.radius, style: .continuous).strokeBorder(Color.secondary.opacity(0.18)))
        .accessibilityIdentifier("agentMessageCard")
    }

    /// Both agents, then the mark at the right; the mark wraps under the names when they don't fit.
    private var head: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { names; Spacer(minLength: 8); markView }
            VStack(alignment: .leading, spacing: 4) { names; markView }
        }
        .font(.footnote.weight(.medium))
        .padding(.horizontal, 14).padding(.vertical, 8)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Message from \(from.name) to \(to.name)\(mark == .needsAction ? ", needs action" : mark == .fyi ? ", FYI" : "")")
    }

    private var names: some View {
        HStack(spacing: 6) {
            who(from)
            Text("→").foregroundStyle(.tertiary)
            who(to)
        }
        .phaseAnimator(pending ? [1, 0.4] : [1]) { v, o in v.opacity(o) } animation: { _ in .easeInOut(duration: 0.8) }
    }

    private func who(_ p: (id: String, name: String)) -> some View {
        HStack(spacing: 5) {
            AgentAvatar(name: p.name, id: p.id, size: 18)
            Text(p.name).lineLimit(1)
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
        Button("FYI") { open = true }
            .font(.caption.monospaced())
            .foregroundStyle(.secondary)
            .buttonStyle(.plain)
            .frame(minHeight: 28)
            .popover(isPresented: $open) {
                Text(note).font(.footnote).padding(12).frame(maxWidth: 280).fixedSize(horizontal: false, vertical: true)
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
        VStack(alignment: .leading, spacing: 6) {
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
                Button("Show all") { withAnimation(.snappy) { all = true } }
                    .font(.caption.weight(.semibold))
                    .frame(minHeight: 32)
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
