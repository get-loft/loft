import SwiftUI

/// The line of a design wait on the iPhone's and Mac's Delivery cards, like the web's DesignWait.tsx: who waits (nothing
/// when `text` is nil: the card says it already, as "Needs you"), then UI grill (or, when the team has no Designer,
/// asking the setup agent for one) and Skip design beside it, and a refusal under them. The buttons go under the text,
/// and under each other when they don't fit side by side.
public struct DesignWaitRow: View {
    @Environment(LoftStore.self) private var store
    let wait: IssueDelivery.DesignWait
    let text: String?
    /// The spec's (or standalone ticket's) number, which UI grill starts `/grill-ui #N` on; nil offers no UI grill (a
    /// plan kept in Loft).
    let spec: Int?
    /// The card's own UI grill in place of the wait's (the end-of-planning card's); `showGrill` false shows none.
    let ownGrill: AnyView?
    let showGrill: Bool
    let openChat: (String) -> Void
    /// Skip design, answering once the card has the new state; nil when the card can't skip.
    let onSkip: (() async throws -> Void)?
    @State private var grilling = false
    /// The Designer whose UI grill started here: its link stays once the server stops naming a Designer.
    @State private var grillSent: IssueDelivery.DesignWait.Designer?
    @State private var asking = false
    @State private var setupSent = false
    @State private var skipping = false
    @State private var error: String?

    public init(wait: IssueDelivery.DesignWait, text: String?, spec: Int?, ownGrill: AnyView? = nil, showGrill: Bool = true,
                openChat: @escaping (String) -> Void, onSkip: (() async throws -> Void)?) {
        self.wait = wait
        self.text = text
        self.spec = spec
        self.ownGrill = ownGrill
        self.showGrill = showGrill
        self.openChat = openChat
        self.onSkip = onSkip
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let text {
                // In the card's own font (the iPhone's cards set theirs), on all its lines beside the buttons' one-line labels.
                Text(text).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("deliveryDesignWait")
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) { buttons }
                VStack(alignment: .leading, spacing: 8) { buttons }
            }
            if let error {
                Text(error).font(.footnote).foregroundStyle(Theme.failureInk).accessibilityIdentifier("designWaitError")
            }
        }
    }

    @ViewBuilder private var buttons: some View {
        if let ownGrill { ownGrill } else if showGrill { offer }
        if let onSkip {
            Button {
                skipping = true
                error = nil
                Task {
                    do { try await onSkip() } catch { self.error = APIError.from(error).localizedDescription }
                    skipping = false
                }
            } label: {
                Label {
                    Text(skipping ? "Skipping…" : "Skip design").oneLine()
                } icon: {
                    if skipping { ProgressView().controlSize(.mini) } else { Image(systemName: "forward.end") }
                }
            }
            .buttonStyle(.borderless)
            .foregroundStyle(Theme.accent)
            .disabled(skipping || grilling || asking || !store.canWrite)
            .accessibilityHint(wait.tickets.count > 1 ? "Builds them now, without mockups. The Designer still reviews them."
                                                      : "Builds it now, without mockups. The Designer still reviews it.")
            .accessibilityIdentifier("designWaitSkip")
        }
    }

    @ViewBuilder private var offer: some View {
        switch wait.offer(spec: spec, grillSent: grillSent, setupSent: setupSent) {
        case .grill(let designer):
            Button { startGrill(designer) } label: {
                Label {
                    Text(grilling ? "Starting…" : "UI grill").oneLine()
                } icon: {
                    if grilling { ProgressView().controlSize(.mini) } else { Image(systemName: "paintpalette") }
                }
            }
            .buttonStyle(.bordered)
            .disabled(grilling || skipping || !store.canWrite)
            .accessibilityHint("Starts \(designer.agentName)'s UI grill on #\(spec ?? 0)")
            .accessibilityIdentifier("designWaitGrill")
        case .grillStarted(let designer):
            Button { openChat(designer.agentId) } label: { Text("UI grill started · open \(designer.agentName)'s chat").oneLine() }
                .buttonStyle(.borderless)
                .foregroundStyle(Theme.accent)
                .accessibilityIdentifier("designWaitGrillStarted")
        case .askSetup(let setup):
            Button { askSetup(setup) } label: {
                Label {
                    Text(asking ? "Sending…" : "Ask \(setup.agentName) for a Designer").oneLine()
                } icon: {
                    if asking { ProgressView().controlSize(.mini) } else { Image(systemName: "paintpalette") }
                }
            }
            .buttonStyle(.bordered)
            .disabled(asking || skipping || !store.canWrite)
            .accessibilityHint(setup.message)
            .accessibilityIdentifier("designWaitSetup")
        case .setupSent(let setup):
            Button { openChat(setup.agentId) } label: { Text("Sent to \(setup.agentName) · open its chat").oneLine() }
                .buttonStyle(.borderless)
                .foregroundStyle(Theme.accent)
                .accessibilityIdentifier("designWaitSetupSent")
        case nil:
            EmptyView()
        }
    }

    private func startGrill(_ designer: IssueDelivery.DesignWait.Designer) {
        guard let spec else { return }
        grilling = true
        error = nil
        Task {
            do {
                if try await store.startUIGrill(agentId: designer.agentId, topic: "#\(spec)") {
                    error = IssueDelivery.DesignWait.busy(designer)
                } else {
                    grillSent = designer
                }
            } catch { self.error = APIError.from(error).localizedDescription }
            grilling = false
        }
    }

    private func askSetup(_ setup: IssueDelivery.DesignWait.Setup) {
        asking = true
        error = nil
        Task {
            await store.send(setup.message, to: setup.agentId)
            setupSent = true
            asking = false
        }
    }
}

private extension Text {
    /// A button label on one line at its full width, so a long one ("Ask lofty for a Designer") stacks the buttons under
    /// each other instead of wrapping inside its button.
    func oneLine() -> some View { lineLimit(1).fixedSize() }
}
