/** Loft issue links (#798): `/issues/<id>`, the issue's page in Loft, relative or as a full Loft URL ending in it.
 *  A GitHub issue link (`/<owner>/<repo>/issues/<n>`) is not one. Mirrors LoftKit's `IssueLink`. */

/** The Loft issue a link points to, or undefined. */
export function issueIdFrom(href: string | undefined): string | undefined {
  if (!href) return undefined;
  let path = href;
  if (/^[a-z][a-z0-9+.-]*:/i.test(href)) {
    if (!/^https?:\/\//i.test(href)) return undefined;
    try {
      path = new URL(href).pathname;
    } catch {
      return undefined;
    }
  } else if (!href.startsWith("/")) return undefined;
  const parts = path.split(/[?#]/)[0].split("/").filter(Boolean);
  return parts.length === 2 && parts[0] === "issues" ? decodeURIComponent(parts[1]) : undefined;
}

/** The Loft issues a message's text links to, in order and once each: Markdown link targets and bare URLs. */
export function issueIds(text: string): string[] {
  const ids: string[] = [];
  for (const m of text.matchAll(/\]\(([^)\s]+)\)|(https?:\/\/[^\s)\]>]+)/g)) {
    const id = issueIdFrom(m[1] ?? m[2]);
    if (id && !ids.includes(id)) ids.push(id);
  }
  return ids;
}
