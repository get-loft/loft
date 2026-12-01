import LoftKit
import SwiftUI

/// A Loft issue a chat message links to (`/issues/<id>`, #798), as a card like the web's: its title, status, spec
/// or ticket, project, a spec's ticket count or a ticket's parent, and Start delivery on a spec waiting for one. A
/// tap opens the issue. An issue this phone can't find gets no card: its link stays a plain link.
struct IssueCard: View {
    @Environment(LoftStore.self) private var store
    let task: HBTask
    @State private var busy = false
    @State private var said: (ok: Bool, text: String)?
    /// Start delivery was tapped on a spec whose tickets wait on another spec: the warning shows in its place.
    @State private var warn = false

    private var isSpec: Bool { (task.labels ?? []).contains { $0.lowercased() == "spec" } }

    /// The spec's tickets, or the ticket's parent.
    private var relation: String? {
        if isSpec {
            let n = task.github?.subTotal ?? store.tasks.filter { $0.parentId == task.id }.count
            return n > 0 ? "\(n) ticket\(n == 1 ? "" : "s")" : nil
        }
        return store.task(task.parentId).map { "Part of \($0.title)" }
    }

    /// A spec waiting for its Delivery: Start delivery shows until it started.
    private var waiting: Bool { task.isDeliverableSpec && store.deliveries[task.id]?.started != true }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            NavigationLink(value: TaskRoute(id: task.id)) {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Label(task.state.label, systemImage: task.state.symbol).foregroundStyle(task.state.color)
                        Text(isSpec ? "Spec" : "Ticket").foregroundStyle(.secondary)
                        if let n = task.github?.shortName { Text(n).foregroundStyle(.secondary) }
                    }
                    .font(.caption.weight(.semibold))
                    Text(task.title.isEmpty ? "Untitled" : task.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .multilineTextAlignment(.leading)
                    let facts = [task.project.isEmpty ? nil : task.project, relation].compactMap { $0 }
                    if !facts.isEmpty {
                        Text(facts.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("\(isSpec ? "Spec" : "Ticket"): \(task.title), \(task.state.label)\(relation.map { ", \($0)" } ?? "")")
            .accessibilityHint("Opens the issue")
            if waiting {
                if warn, let waits = store.deliveries[task.id]?.waitsOn, !waits.isEmpty {
                    StartWarning(waits: waits, onStart: { warn = false; start() }, onCancel: { warn = false },
                                 onStarted: { Task { try? await store.loadDelivery(task.id) } })
                } else {
                    Button {
                        if store.deliveries[task.id]?.waitsOn?.isEmpty == false { warn = true; said = nil } else { start() }
                    } label: {
                        Label {
                            Text(busy ? "Starting delivery…" : "Start delivery")
                        } icon: {
                            if busy { ProgressView().controlSize(.mini) } else { Image(systemName: "play.fill") }
                        }
                    }
                    .buttonStyle(.accent)
                    .disabled(busy || !store.canWrite)
                    .accessibilityIdentifier("issueCardStart")
                }
            }
            if let said {
                Text(said.text).font(.footnote).foregroundStyle(said.ok ? Color.secondary : Theme.failureInk)
            }
        }
        .padding(12)
        .background(Theme.card, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .accessibilityIdentifier("issueCard")
        .task(id: task.id) { if task.isDeliverableSpec { try? await store.loadDelivery(task.id) } }
    }

    private func start() {
        busy = true
        said = nil
        Task {
            do {
                said = try await store.deliveryAction(task.id, .start).map { (true, $0) }
            } catch {
                said = (false, APIError.from(error).localizedDescription)
            }
            busy = false
        }
    }
}
