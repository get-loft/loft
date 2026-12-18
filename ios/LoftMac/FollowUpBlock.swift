import LoftKit
import SwiftUI

/// A Follow-up's block on its page (#744), like the web's FollowUpPanel and the iPhone's section: the eyebrow with its
/// severity at the right (saved at once), who found it, on which ticket of which spec and how many times it was seen,
/// then Start delivery, Fix in this Delivery… while a spec of its project has its PR open, and Dismiss…, each of the last
/// two in a sheet with the web's words. While the Lead rewrites it as a ticket: what it's doing, or its question.
/// Closed: how, and Reopen.
struct FollowUpBlock: View {
    @Environment(LoftStore.self) private var store
    @Environment(MacNav.self) private var nav
    let task: HBTask

    private enum Busy: Equatable { case severity, start, fix, dismiss, reopen }

    @State private var busy: Busy?
    @State private var error: String?
    @State private var choices: [FixChoice] = []
    @State private var picksFix = false
    @State private var asksDismiss = false

    var body: some View {
        let panel = FollowUps.panel(task, name: { store.agent($0)?.name })
        Section {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("Follow-up").eyebrow()
                    Spacer()
                    if panel == .open { severity }
                }
                switch panel {
                case .open: openRows
                case .working(let text, let since):
                    TimelineView(.periodic(from: .now, by: 1)) { ctx in
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Text("✻").foregroundStyle(Theme.accent)
                            Text("\(RunTimer.elapsed(since: since, now: ctx.date)) · \(text)").monospacedDigit()
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("followUpRewriting")
                    }
                case .asking(let text):
                    Text(text).foregroundStyle(Theme.attentionInk).accessibilityIdentifier("followUpAsks")
                    Button("Answer in Needs you") { nav.open(.needsYouItem(FollowUps.answerItem(task))) }
                        .accessibilityIdentifier("followUpAnswer")
                case .closed(let text):
                    Text(text).foregroundStyle(.secondary).accessibilityIdentifier("followUpClosed")
                    HStack {
                        Button { run(.reopen) { try await store.followUp(task.id, .reopen) } } label: { Label("Reopen", systemImage: "arrow.uturn.backward") }
                            .disabled(busy != nil || !store.canWrite)
                            .accessibilityIdentifier("followUpReopen")
                        if busy != nil { ProgressView().controlSize(.small) }
                    }
                }
                if let error { Text(error).font(.footnote).foregroundStyle(Theme.failureInk) }
            }
            .padding(.vertical, 4)
        }
        // Fix in this Delivery shows only while a spec of the project has its PR open: read again as the issue changes.
        .task(id: "\(task.id)|\(task.updatedAt.timeIntervalSince1970)|\(panel == .open)") { await readChoices(open: panel == .open) }
        .sheet(isPresented: $picksFix) {
            FixSheet(choices: choices) { c in
                picksFix = false
                run(.fix) {
                    do {
                        try await store.startFollowUp(task.id, .fix(repo: c.repo, spec: c.spec))
                    } catch {
                        await readChoices(open: true)
                        throw error
                    }
                }
            }
        }
        .sheet(isPresented: $asksDismiss) {
            DismissSheet { why in
                asksDismiss = false
                run(.dismiss) { try await store.followUp(task.id, .dismiss(reason: why)) }
            }
        }
    }

    private var severity: some View {
        Picker("Severity", selection: Binding(get: { FollowUps.severity(task) }, set: { s in
            guard s != FollowUps.severity(task) else { return }
            run(.severity) { try await store.followUp(task.id, .severity(s)) }
        })) {
            ForEach(FollowUps.Severity.allCases) { Text($0.word).tag($0) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .disabled(busy != nil || !store.canWrite)
        .accessibilityIdentifier("followUpSeverity")
    }

    @ViewBuilder private var openRows: some View {
        let f = task.followUp
        let spec = f.flatMap { store.task($0.specId) }.flatMap { SpecViews.isSpec($0) ? $0.title : nil }
        Text(FollowUps.foundLine(task, finder: f.flatMap { FollowUps.finder($0, current: store.agent($0.foundBy)?.name) }, spec: spec))
            .foregroundStyle(.secondary)
            .textSelection(.enabled)
            .accessibilityIdentifier("followUpFound")
        HStack(spacing: 8) {
            Button { run(.start) { try await store.startFollowUp(task.id, .start) } } label: { Label("Start delivery", systemImage: "play.fill") }
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier("followUpStart")
            if !choices.isEmpty {
                Button("Fix in this Delivery…") { error = nil; picksFix = true }.accessibilityIdentifier("followUpFix")
            }
            Button("Dismiss…") { error = nil; asksDismiss = true }.accessibilityIdentifier("followUpDismiss")
            if busy != nil { ProgressView().controlSize(.small) }
        }
        .disabled(busy != nil || !store.canWrite)
        Text(FollowUps.startHint).font(.footnote).foregroundStyle(.secondary)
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

/// Fix in this Delivery always asks which spec: one choice per spec of the project whose PR is open, the one whose
/// Delivery found it first and picked, each with where its Delivery is. From its page and its Needs you item.
struct FixSheet: View {
    @Environment(\.dismiss) private var dismiss
    let choices: [FixChoice]
    let fix: (FixChoice) -> Void
    @State private var picked: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(FollowUps.fixTitle).font(.headline)
            Text(FollowUps.fixMessage).foregroundStyle(.secondary)
            Picker("Spec", selection: $picked) {
                ForEach(choices) { c in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(c.label)
                        if let line = c.line { Text(line).font(.caption.monospaced()).foregroundStyle(.secondary) }
                    }
                    .tag(String?.some(c.id))
                }
            }
            .pickerStyle(.radioGroup)
            .labelsHidden()
            .accessibilityIdentifier("followUpFixChoices")
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Fix in this Delivery") { if let c = choices.first(where: { $0.id == picked }) { fix(c) } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(picked == nil)
                    .accessibilityIdentifier("followUpFixConfirm")
            }
        }
        .padding(20)
        .frame(width: 420)
        .onAppear { picked = picked ?? choices.first?.id }
    }
}

/// Dismiss asks first, with the reason, maybe none. From its page and its Needs you item.
struct DismissSheet: View {
    @Environment(\.dismiss) private var dismiss
    let confirm: (String) -> Void
    @State private var reason = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(FollowUps.dismissTitle).font(.headline)
            Text(FollowUps.dismissMessage).foregroundStyle(.secondary)
            TextField("Why (optional)", text: $reason, axis: .vertical)
                .lineLimit(2...4)
                .accessibilityIdentifier("followUpDismissReason")
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Dismiss", role: .destructive) { confirm(reason.trimmingCharacters(in: .whitespacesAndNewlines)) }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("followUpDismissConfirm")
            }
        }
        .padding(20)
        .frame(width: 420)
    }
}
