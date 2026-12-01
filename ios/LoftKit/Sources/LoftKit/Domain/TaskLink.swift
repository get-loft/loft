import Foundation

/// Task links: the app's own `loft://task/<id>`, and the web app's `…/tasks/<id>` (the forms the backend
/// recognises in a message, #116).
public enum TaskLink {
    public static func url(_ id: String) -> URL { URL(string: "loft://task/\(id)")! }

    /// The task a link points to, or nil.
    public static func id(from url: URL) -> String? {
        if url.scheme == "loft", url.host == "task" {
            let id = url.pathComponents.dropFirst().first ?? ""
            return id.isEmpty ? nil : id.lowercased()
        }
        let parts = url.pathComponents
        if let i = parts.lastIndex(of: "tasks"), i + 1 < parts.count, !parts[i + 1].isEmpty { return parts[i + 1].lowercased() }
        return nil
    }
}

/// Loft issue links (#798): `/issues/<id>`, the issue's page in Loft, relative or as a full Loft URL ending in it.
/// A GitHub issue link (`/<owner>/<repo>/issues/<n>`), or one on another host, is not one.
public enum IssueLink {
    /// The Loft issue a link points to, or nil: a relative link, or a full one on `loftHost`, the connected Loft.
    public static func id(from url: URL, loftHost: String?) -> String? {
        if url.scheme != nil || url.host != nil {
            guard url.scheme == "http" || url.scheme == "https", let host = url.host(), let loftHost,
                  host.lowercased() == loftHost.lowercased() else { return nil }
        }
        let parts = url.pathComponents.filter { $0 != "/" }
        guard parts.count == 2, parts[0] == "issues", !parts[1].isEmpty else { return nil }
        return parts[1]
    }

    /// The Loft issues a message's text links to, in order and once each: markdown link targets and bare URLs.
    public static func ids(in text: String, loftHost: String?) -> [String] {
        let pattern = #"\]\(([^)\s]+)\)|(https?://[^\s)\]>]+)"#
        guard let re = try? NSRegularExpression(pattern: pattern) else { return [] }
        var ids: [String] = []
        for m in re.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
            let r = m.range(at: 1).location != NSNotFound ? m.range(at: 1) : m.range(at: 2)
            guard let range = Range(r, in: text), let url = URL(string: String(text[range])),
                  let id = id(from: url, loftHost: loftHost), !ids.contains(id) else { continue }
            ids.append(id)
        }
        return ids
    }
}
