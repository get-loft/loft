import LoftKit
import SwiftUI

/// "Suggested" replies, the options the agent listed or the on-device model's: dashed, so they read as suggestions
/// rather than actions. A tap fills in the reply; you send it.
struct SuggestedReplies: View {
    let replies: [String]
    let pick: (String) -> Void

    var body: some View {
        HStack(spacing: 6) {
            Text("Suggested").font(.caption2).foregroundStyle(.secondary)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(replies, id: \.self) { r in
                        Button { pick(r) } label: {
                            // A long listed option wraps to two lines instead of one very wide chip; VoiceOver reads it whole.
                            Text(r).font(.footnote).lineLimit(2).multilineTextAlignment(.leading)
                                .frame(width: r.count > 34 ? 220 : nil, alignment: .leading)
                                .padding(.horizontal, 10).padding(.vertical, 5)
                                .overlay(Capsule().strokeBorder(Theme.accent.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [4, 3])))
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(Theme.accent)
                        .accessibilityLabel("Suggested reply: \(r)")
                        .accessibilityHint("Fills in the reply; you send it")
                    }
                }
            }
        }
    }
}
