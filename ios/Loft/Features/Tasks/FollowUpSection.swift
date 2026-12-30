import LoftKit
import SwiftUI

/// A Follow-up's section on its page (#744), under the header, like the web's FollowUpPanel. Open: who found it, on which
/// ticket of which spec and how many times it was seen, its severity (saved at once), Start delivery, Fix in this
/// Delivery… while a spec of its project has its PR open (it asks which), and Dismiss… (it asks why). While the Lead
/// rewrites it as a ticket: what it's doing, or its question. Closed: how, and Reopen. Once the Lead wrote the ticket
/// it isn't a Follow-up any more, and the page shows its Delivery card instead.
struct FollowUpSection: View {
    @Environment(LoftStore.self) private var store
    @Environment(Router.self) private var router
    let task: HBTask

    private enum Busy: Equatable { case severity, start, fix, dismiss, reopen }

    @State private var busy: Busy?
    @State private var error: String?
    @State private var choices: [FixChoice] = []
    @State private var picksFix = false
    @State private var asksDismiss = false
    @State private var reason = ""

    var body: some View {
        let panel = FollowUps.panel(task, name: { store.agent($0)?.name })
        Section {
            switch panel {
            case .open: openRows
            case .working(let text, let since):
                RewriteLine(text: text, since: since)
            case .asking(let text):
                Label(text, systemImage: "person.fill").font(.subheadline).foregroundStyle(Theme.attentionInk)
                    .accessibilityIdentifier("followUpAsks")
                Button { router.openLink(.needsYouItem(FollowUps.answerItem(task))) } label: {
                    Label("Answer in Needs you", systemImage: "arrow.right.circle")
                }
                .accessibilityIdentifier("followUpAnswer")
            case .closed(let text):
                Text(text).font(.subheadline).accessibilityIdentifier("followUpClosed")
                button(.reopen, "Reopen", symbol: "arrow.uturn.backward.circle") { try await store.followUp(task.id, .reopen) }
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill").font(.footnote).foregroundStyle(Theme.failureInk)
            }
        } header: {
            Text("Follow-up")
        } footer: {
            if panel == .open { Text(FollowUps.startHint) }
        }
        // Fix in this Delivery shows only while a spec of the project has its PR open: read again as the issue changes.
        .task(id: "\(task.id)|\(task.updatedAt.timeIntervalSince1970)|\(panel == .open)") { await readChoices(open: panel == .open) }
        .modifier(FollowUpQuestions(picksFix: $picksFix, asksDismiss: $asksDismiss, reason: $reason, choices: choices, fix: { c in
            run(.fix) {
                do {
                    try await store.startFollowUp(task.id, .fix(repo: c.repo, spec: c.spec))
                } catch {
                    // Refused (its spec PR merged meanwhile): that spec leaves the choices.
                    await readChoices(open: true)
                    throw error
                }
            }
        }, dismiss: { why in
            run(.dismiss) { try await store.followUp(task.id, .dismiss(reason: why)) }
        }))
    }

    @ViewBuilder private var openRows: some View {
        let f = task.followUp
        let spec = f.flatMap { store.task($0.specId) }.flatMap { SpecViews.isSpec($0) ? $0.title : nil }
        Text(FollowUps.foundLine(task, finder: f.flatMap { FollowUps.finder($0, current: store.agent($0.foundBy)?.name) }, spec: spec))
            .font(.subheadline)
            .accessibilityIdentifier("followUpFound")
        VStack(alignment: .leading, spacing: 6) {
            Text("Severity").font(.footnote).foregroundStyle(.secondary)
            Picker("Severity", selection: Binding(get: { FollowUps.severity(task) }, set: { s in
                guard s != FollowUps.severity(task) else { return }
                run(.severity) { try await store.followUp(task.id, .severity(s)) }
            })) {
                ForEach(FollowUps.Severity.allCases) { Text($0.word).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .disabled(busy != nil || !store.canWrite)
            .accessibilityIdentifier("followUpSeverity")
        }
        .padding(.vertical, 2)
        button(.start, "Start delivery", symbol: "play.fill") { try await store.startFollowUp(task.id, .start) }
        if !choices.isEmpty {
            Button { error = nil; picksFix = true } label: { label(.fix, "Fix in this Delivery…", symbol: "plus") }
                .disabled(busy != nil || !store.canWrite)
                .accessibilityIdentifier("followUpFix")
        }
        Button(role: .destructive) { error = nil; reason = ""; asksDismiss = true } label: {
            label(.dismiss, "Dismiss…", symbol: "xmark").failureInkWhenEnabled()
        }
        .disabled(busy != nil || !store.canWrite)
        .accessibilityIdentifier("followUpDismiss")
    }

    /// A row button: a spinner in place of its icon while its request runs, like the Delivery card's.
    private func button(_ b: Busy, _ title: String, symbol: String, _ f: @escaping () async throws -> Void) -> some View {
        Button { run(b, f) } label: { label(b, title, symbol: symbol) }
            .disabled(busy != nil || !store.canWrite)
            .accessibilityIdentifier("followUp-\(title)")
    }

    private func label(_ b: Busy, _ title: String, symbol: String) -> some View {
        Label {
            Text(title)
        } icon: {
            if busy == b { ProgressView().controlSize(.mini) } else { Image(systemName: symbol) }
        }
    }

    private func run(_ b: Busy, _ f: @escaping () async throws -> Void) {
        busy = b
        error = nil
        Task {
            do { try await f() } catch { self.error = APIError.from(error).localizedDescription }
            busy = nil
        }
    }

    private func readChoices(open: Bool) async {
        guard open else { choices = []; return }
        choices = (try? await store.fixChoices(task.id)) ?? []
    }
}

/// Fix in this Delivery's question (which spec, one button per choice) and Dismiss's (why, maybe nothing), the same on a
/// Follow-up's page and its Needs you item. `fix` and `dismiss` run the answer.
struct FollowUpQuestions: ViewModifier {
    @Binding var picksFix: Bool
    @Binding var asksDismiss: Bool
    @Binding var reason: String
    let choices: [FixChoice]
    let fix: (FixChoice) -> Void
    let dismiss: (String) -> Void

    func body(content: Content) -> some View {
        content
            .confirmationDialog(FollowUps.fixTitle, isPresented: $picksFix, titleVisibility: .visible) {
                ForEach(choices) { c in Button(c.label) { fix(c) } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(FollowUps.fixMessage)
            }
            .alert(FollowUps.dismissTitle, isPresented: $asksDismiss) {
                TextField("Why (optional)", text: $reason)
                Button("Cancel", role: .cancel) {}
                Button("Dismiss", role: .destructive) { dismiss(reason.trimmingCharacters(in: .whitespacesAndNewlines)) }
            } message: {
                Text(FollowUps.dismissMessage)
            }
    }
}

/// The Lead rewriting it: ✻, the time since Start delivery, and what it's doing.
private struct RewriteLine: View {
    let text: String
    let since: Date?

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { ctx in
            let line = "\(RunTimer.elapsed(since: since, now: ctx.date)) · \(text)"
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text("✻").foregroundStyle(Theme.accent)
                Text(line).monospacedDigit()
            }
            .font(.subheadline)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(line)
            .accessibilityIdentifier("followUpRewriting")
        }
    }
}
