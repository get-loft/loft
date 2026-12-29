import SwiftUI

/// How a Needs you row merges: `ask` opens the confirm of the list it's in; `busy` is the item merging now.
public struct MergeAsking: Sendable {
    public var busy: String?
    public var ask: @MainActor @Sendable (NeedsYouItem) -> Void = { _ in }
}

extension EnvironmentValues {
    @Entry public var needsYouMerge = MergeAsking()
}

extension View {
    /// Merge on the Needs you rows inside asks first (`MergeAsk`). On the list, not the row: a row that leaves the list
    /// takes its alerts with it, and what went wrong would never be read.
    public func confirmsNeedsYouMerge() -> some View { modifier(MergeConfirm()) }
}

private struct MergeConfirm: ViewModifier {
    @Environment(LoftStore.self) private var store
    @State private var asked: MergeAsk?
    @State private var busy: String?
    @State private var failure: Failure?

    private struct Failure { var title: String; var message: String }

    func body(content: Content) -> some View {
        content
            .environment(\.needsYouMerge, MergeAsking(busy: busy) { asked = MergeAsk($0) })
            .alert(asked?.title ?? "", isPresented: Binding(get: { asked != nil }, set: { if !$0 { asked = nil } }), presenting: asked) { ask in
                Button("Cancel", role: .cancel) {}
                #if os(macOS)
                Button(ask.confirm) { merge(ask) }.keyboardShortcut(.defaultAction)
                #else
                // Not the default there: iOS fills that one with the accent and writes on it in white, which doesn't read.
                Button(ask.confirm) { merge(ask) }
                #endif
            } message: { Text(verbatim: $0.message) }
            .alert(failure?.title ?? "", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } }), presenting: failure) { _ in
                Button("OK", role: .cancel) {}
            } message: { Text(verbatim: $0.message) }
    }

    /// Any press closes the alert, one that came too early to count too: it opens again, so it never looks merged. Once
    /// the alert is gone: one asked for while it closes doesn't show.
    private func askAgain(_ ask: MergeAsk) {
        Task {
            try? await Task.sleep(for: .milliseconds(500))
            if asked == nil, busy == nil { asked = ask }
        }
    }

    /// Sends what was on screen when Merge was pressed; the server too refuses one that differs by now.
    private func merge(_ ask: MergeAsk) {
        guard busy == nil else { return }
        guard ask.takesPress() else { return askAgain(ask) }
        let offered = ask.stillOffered(in: store.needsYou?.items ?? [])
        busy = ask.item.id
        Task {
            defer { busy = nil }
            do {
                guard offered else {
                    await store.refreshNeedsYou()
                    failure = Failure(title: "Not merged", message: MergeAsk.changed)
                    return
                }
                store.needsYouNotice = try await store.perform(ask.action) ? "Merged" : "Already done"
            } catch {
                let e = APIError.from(error)
                await store.refreshNeedsYou()
                failure = Failure(title: e.title, message: e.suggestion)
            }
        }
    }
}
