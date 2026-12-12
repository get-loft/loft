import LoftKit
import SwiftUI

/// The Delivery card on a spec's or standalone ticket's issue page, like the web's: Start delivery until it
/// started, then who has which ticket on which PR, where it stands (running, stalled and why, paused, needs you,
/// final review or done), the tickets it skips, and Pause or Resume when they apply. While its tickets wait for the
/// design it says who waits, with UI grill and Skip design: as "Needs you" when the wait is all that holds it. It stays
/// live from the server's `delivery` events.
struct DeliveryCardSection: View {
    @Environment(LoftStore.self) private var store
    @Environment(Router.self) private var router
    let task: HBTask
    @State private var busy: IssueDeliveryAction?
    @State private var said: (ok: Bool, text: String)?
    /// Start delivery was tapped on a spec whose tickets wait on another spec: the warning shows in its place.
    @State private var warn = false

    var body: some View {
        let d = store.deliveries[task.id]
        let number = task.github?.number ?? 0
        Section {
            VStack(alignment: .leading, spacing: 4) {
                if let wait = d?.designHolds {
                    // Only the design holds it: "Needs you" and who waits, in place of its state line, with the buttons under it.
                    DesignNeedsYou(wait: wait) { waitRow(wait, text: nil) }
                        .padding(.bottom, 6)
                }
                Text(intro(d, number)).font(.subheadline).foregroundStyle(.secondary)
                ForEach(d?.runningLines ?? [], id: \.self) { line in
                    Text(line).font(.subheadline).accessibilityIdentifier("deliveryRunning")
                }
                if let line = SpecViews.waitingOnYouLine(d?.waitingOnYou) {
                    Text(line).font(.subheadline).foregroundStyle(Theme.attentionInk).accessibilityIdentifier("deliveryWaitingOnYou")
                }
                if let waiting = SpecViews.waitingLine(d?.waitingForLead) {
                    Text(waiting).font(.subheadline).foregroundStyle(Theme.attentionInk).accessibilityIdentifier("deliveryWaiting")
                }
                if let d, (d.line != nil && d.designHolds == nil) || d.measuresLine() != nil {
                    // Waiting for CI counts its minutes, and opens the Checks tab on GitHub. Its measures go under it, their
                    // time moving with the same clock while it runs.
                    TimelineView(.periodic(from: .now, by: 30)) { tl in
                        VStack(alignment: .leading, spacing: 2) {
                            if d.designHolds == nil, let line = d.line(now: tl.date) {
                                if let url = d.lineLink {
                                    Link(destination: url) {
                                        HStack(spacing: 4) { Text(line.text); Image(systemName: "arrow.up.right.square").imageScale(.small) }
                                    }
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(color(line.tone))
                                    .buttonStyle(.borderless)
                                    .accessibilityHint("Opens the CI checks on GitHub")
                                    .accessibilityIdentifier("deliveryState")
                                } else {
                                    Text(line.text)
                                        .font(.subheadline.weight(.medium))
                                        .foregroundStyle(color(line.tone))
                                        .accessibilityIdentifier("deliveryState")
                                }
                            }
                            if let measures = d.measuresLine(now: tl.date) {
                                // Wraps at the larger text sizes rather than cutting.
                                Text(measures)
                                    .font(.footnote).foregroundStyle(.secondary).monospacedDigit()
                                    .fixedSize(horizontal: false, vertical: true)
                                    .accessibilityIdentifier("deliveryMeasures")
                            }
                        }
                    }
                }
                // Its tickets wait for the design: say so, with UI grill and Skip design, above Start delivery or under the state
                // line once it started, a little apart so it doesn't read as part of the paragraph above.
                if let d, let wait = d.designWait, d.designHolds == nil {
                    waitRow(wait, text: d.designWaitLine).padding(.top, 4)
                }
            }
            .padding(.vertical, 2)
            // The separator under it starts at the card's text, not at a button's label inside the design wait.
            .alignmentGuide(.listRowSeparatorLeading) { $0[.leading] }
            if let skipped = d?.skippedTickets, !skipped.isEmpty {
                ForEach(skipped, id: \.number) { x in
                    Text("Skipped #\(x.number) \(x.title): it \(x.skipped), so it's being built elsewhere. It counts as done when it closes.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            }
            if d?.started != true {
                if warn, let waits = d?.waitsOn, !waits.isEmpty {
                    StartWarning(waits: waits, onStart: { warn = false; run(.start) }, onCancel: { warn = false },
                                 onStarted: { Task { try? await store.loadDelivery(task.id) } })
                } else {
                    button(.start, "Start delivery", "Starting delivery…", symbol: "play.fill")
                }
                // The spec's UI grill is running: Start delivery waits for it, and this opens the Designer's chat.
                if let hold = d?.uiGrillHold {
                    Button { router.open(.chat(agentId: hold.agentId)) } label: {
                        Label(hold.label, systemImage: "paintpalette")
                    }
                    .font(.footnote)
                    .accessibilityHint(hold.why)
                    .accessibilityIdentifier("deliveryUIGrillHold")
                }
            }
            if d?.showsPause == true {
                button(.pause, "Pause", "Pausing…", symbol: "pause.fill")
            }
            if d?.showsResume == true {
                button(.resume, "Resume", "Resuming…", symbol: "play.fill")
            }
            if d?.showsReopen == true {
                button(.reopen, "Reopen delivery", "Reopening…", symbol: "arrow.uturn.backward.circle")
            }
            if let said {
                Text(said.text).font(.footnote).foregroundStyle(said.ok ? Color.secondary : Theme.failureInk)
                    .accessibilityIdentifier("deliverySaid")
            }
        } header: {
            Text("Delivery")
        }
        .task(id: task.id) { try? await store.loadDelivery(task.id) }
        .onAppear { store.showDeliveryCard(task.id) }
        .onDisappear { store.hideDeliveryCard(task.id) }
        .onChange(of: task.id) { old, new in
            store.hideDeliveryCard(old)
            store.showDeliveryCard(new)
        }
    }

    /// The design wait's buttons (with who waits, unless the card says it already): Skip design frees a standalone ticket,
    /// or every ticket of a spec that waits.
    private func waitRow(_ wait: IssueDelivery.DesignWait, text: String?) -> some View {
        DesignWaitRow(wait: wait, text: text, spec: task.github?.number, openChat: { router.open(.chat(agentId: $0)) },
                      onSkip: { try await store.skipIssueDesign(task.id) })
            .font(.subheadline)
    }

    /// What it does before it starts; who has it once it did.
    private func intro(_ d: IssueDelivery?, _ n: Int) -> String {
        if let d, d.started { return d.progressLine(issue: n) }
        return task.isDeliverableSpec
            ? "Loft builds the open sub-issues of #\(n) one at a time on its spec branch and draft spec PR, starting with the first unblocked one on the team's Dev."
            : "Loft opens a ticket/\(n) branch and a draft PR that closes #\(n), then has the team's Dev build it and QA, Security and Code Review check it."
    }

    private func color(_ tone: IssueDelivery.Tone) -> Color {
        switch tone {
        case .running, .ci, .final: Theme.accent
        case .stalled: Theme.failureInk
        case .paused: .secondary
        case .needsYou: Theme.attentionInk
        case .done: Theme.workingInk
        }
    }

    /// A card button: a spinner in place of its icon while its request runs, and every button disabled meanwhile.
    private func button(_ action: IssueDeliveryAction, _ title: String, _ pendingTitle: String, symbol: String) -> some View {
        Button {
            if action == .start, store.deliveries[task.id]?.waitsOn?.isEmpty == false { warn = true; said = nil } else { run(action) }
        } label: {
            Label {
                Text(busy == action ? pendingTitle : title)
            } icon: {
                if busy == action { ProgressView().controlSize(.mini) } else { Image(systemName: symbol) }
            }
        }
        .disabled(busy != nil || !store.canWrite || (action == .start && store.deliveries[task.id]?.uiGrillHold != nil))
        .accessibilityIdentifier("delivery-\(action.rawValue)")
    }

    private func run(_ action: IssueDeliveryAction) {
        busy = action
        said = nil
        Task {
            do {
                let message = try await store.deliveryAction(task.id, action)
                said = message.map { (true, $0) }
            } catch {
                said = (false, APIError.from(error).localizedDescription)
            }
            busy = nil
        }
    }
}

/// A started Delivery held only by the design, like the mockup and the web's StartedCard: "Needs you" in the warn tone,
/// who waits, then the wait's buttons (`buttons`).
struct DesignNeedsYou<Buttons: View>: View {
    let wait: IssueDelivery.DesignWait
    @ViewBuilder let buttons: Buttons

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "person")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.attentionInk)
                .frame(width: 32, height: 32)
                .background(Theme.attention.opacity(0.18), in: Circle())
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("Needs you").font(.headline)
                Text(wait.reason(started: true))
                    .font(.subheadline)
                    .foregroundStyle(Theme.attentionInk)
                    // All its lines, beside the buttons' one-line labels.
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("deliveryState")
                buttons.padding(.top, 8)
            }
        }
    }
}

/// On a spec's ticket's own page, while it waits for the design (and for nothing else): the wait line, with the spec's UI
/// grill and a Skip design that frees only this ticket (the spec's page frees them all), like the web's SpecTicketWait.
struct SpecTicketWaitSection: View {
    @Environment(LoftStore.self) private var store
    @Environment(Router.self) private var router
    let found: SpecViews.TicketDesignWait

    var body: some View {
        Section("Delivery") {
            DesignWaitRow(wait: found.wait, text: found.wait.text(started: false, standalone: true), spec: found.delivery.local ? nil : found.delivery.spec,
                          openChat: { router.open(.chat(agentId: $0)) },
                          onSkip: { try await store.skipDesign(repo: found.delivery.repo, spec: found.delivery.spec, ticket: found.number) })
                .font(.subheadline)
                .padding(.vertical, 2)
                .accessibilityIdentifier("ticketDesignWait")
        }
    }
}
