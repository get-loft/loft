import SwiftUI

/// Lays children out left to right and wraps onto new lines, like text.
public struct FlowLayout: Layout {
    private let spacing: CGFloat

    public init(spacing: CGFloat = 8) { self.spacing = spacing }

    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = arrange(width: proposal.width ?? .infinity, subviews: subviews)
        let height = rows.map(\.height).reduce(0, +) + spacing * CGFloat(max(rows.count - 1, 0))
        // Take the whole offered width: answering with the narrower content width made the parent
        // place us in less room than we measured for, so rows wrapped again and overlapped what follows.
        let width = proposal.width.map { $0.isFinite ? $0 : nil } ?? nil
        return CGSize(width: width ?? (rows.map(\.width).max() ?? 0), height: height)
    }

    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for row in arrange(width: bounds.width, subviews: subviews) {
            var x = bounds.minX
            for i in row.indices {
                let size = row.sizes[i - row.indices.lowerBound]
                subviews[i].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(width: size.width, height: size.height))
                x += size.width + spacing
            }
            y += row.height + spacing
        }
    }

    private struct Row {
        var indices: Range<Int>
        var sizes: [CGSize]
        var width: CGFloat { sizes.map(\.width).reduce(0, +) }
        var height: CGFloat { sizes.map(\.height).max() ?? 0 }
    }

    private func arrange(width: CGFloat, subviews: Subviews) -> [Row] {
        var rows: [Row] = []
        var start = 0
        var sizes: [CGSize] = []
        var x: CGFloat = 0
        for (i, sub) in subviews.enumerated() {
            // A child wider than the line gets the whole line and wraps its own text.
            var size = sub.sizeThatFits(.unspecified)
            if size.width > width { size = sub.sizeThatFits(ProposedViewSize(width: width, height: nil)) }
            if !sizes.isEmpty, x + spacing + size.width > width {
                rows.append(Row(indices: start..<i, sizes: sizes))
                start = i; sizes = []; x = 0
            }
            x += (sizes.isEmpty ? 0 : spacing) + size.width
            sizes.append(size)
        }
        if !sizes.isEmpty { rows.append(Row(indices: start..<subviews.count, sizes: sizes)) }
        return rows
    }
}
