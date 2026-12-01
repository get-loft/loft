/** Loft issue links (#798): `/issues/<id>`, the issue's page in Loft, relative or as a full URL on this Loft's host
 *  (or a loopback one, which the chat points at this host). A GitHub issue link (`/<owner>/<repo>/issues/<n>`) or one
 *  on another host is not one. Mirrors LoftKit's `IssueLink`. */

const LOOPBACK = new Set(["localhost", "127.0.0.1", "0.0.0.0", "[::1]"]);

/** The Loft issue a link points to, or undefined. `here`: the host serving this Loft. */
export function issueIdFrom(href: string | undefined, here = globalThis.location?.hostname ?? ""): string | undefined {
  if (!href) return undefined;
  let path = href;
  if (/^[a-z][a-z0-9+.-]*:/i.test(href)) {
    if (!/^https?:\/\//i.test(href)) return undefined;
    try {
      const url = new URL(href);
      const host = url.hostname.toLowerCase();
      if (host !== here.toLowerCase() && !LOOPBACK.has(host)) return undefined;
      path = url.pathname;
    } catch {
      return undefined;
    }
  } else if (!href.startsWith("/")) return undefined;
  const parts = path.split(/[?#]/)[0].split("/").filter(Boolean);
  if (parts.length !== 2 || parts[0] !== "issues") return undefined;
  // A malformed escape ("/issues/100%") isn't an issue's link: it stays a plain one.
  try {
    return decodeURIComponent(parts[1]);
  } catch {
    return undefined;
  }
}

/** The Loft issues a message's text links to, in order and once each: Markdown link targets and bare URLs. */
export function issueIds(text: string, here = globalThis.location?.hostname ?? ""): string[] {
  const ids: string[] = [];
  for (const m of text.matchAll(/\]\(([^)\s]+)\)|(https?:\/\/[^\s)\]>]+)/g)) {
    const id = issueIdFrom(m[1] ?? m[2], here);
    if (id && !ids.includes(id)) ids.push(id);
  }
  return ids;
}
