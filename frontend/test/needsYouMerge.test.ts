// Merge in Needs you and on the Home asks first (#901), in jsdom against a fake API: the confirm names the method and the
// branch it goes into, only Confirm merges, and nothing merges once the item changed or left the list.
import { after, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import { mergeWords, stillOffered, type NeedsYouItem } from "../src/lib/needsYou.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
// The page's one event stream: it opens at once, and `changed` speaks on it.
let stream: { onmessage?: (e: { data: string }) => void; onopen?: () => void } = {};
Object.assign(globalThis, {
  EventSource: class { constructor() { stream = this as any; queueMicrotask(() => stream.onopen?.()); } addEventListener() {} removeEventListener() {} close() {} },
  ResizeObserver: class { observe() {} unobserve() {} disconnect() {} },
});

const pr = (over: Partial<NeedsYouItem> = {}, body: object = {}): NeedsYouItem => ({
  id: "pr:pr1:abc", type: "pr_ready", urgency: 1, agent: null, task_id: null, title: "acme/kiln#7: Fix login", reason: "Ready to merge, 3 checks passed.",
  text: "fix/login → main · +4 −1 in 2 files", created_at: new Date().toISOString(), age_seconds: 0, links: [], project: "kiln", pr: { number: 7, title: "Fix login" },
  branches: { from: "fix/login", into: "main" },
  actions: [
    { kind: "merge", label: "Merge", method: "POST", path: "/api/pull-requests/pr1/merge", body: { method: "squash", sha: "abc", base: "main", ready: true, ...body } },
    { kind: "dismiss", label: "Done", method: "POST", path: "/api/needs-you/x/dismiss", body: {} },
  ],
  ...over,
});
const plan = (): NeedsYouItem => pr({
  id: "merge:loft:shop:1", type: "delivery_merge", title: 'Merge "Menu sync"', pr: null, text: "",
  branches: { from: "spec/1-menu-sync", into: "main in api and master in web" },
  actions: [{ kind: "merge", label: "Merge", method: "POST", path: "/api/deliveries/merge", body: { repo: "loft:shop", spec: 1, into: "main in api and master in web" } }],
});

let items: NeedsYouItem[] = [];
let merges: { url: string; body: unknown }[] = [];
let refuse: string | null = null;
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
  if (url.endsWith("/merge")) {
    merges.push({ url, body: JSON.parse(String(init!.body)) });
    return refuse ? json({ error: refuse }, 400) : json({ ok: true });
  }
  if (url.includes("/needs-you?")) return json({ version: 1, count: items.length, urgent: 0, new: 0, new_urgent: 0, generated_at: "", items });
  return json([]);
}) as typeof fetch;

let vite: ViteDevServer;
const pages: Record<string, (p: object) => ReactNode> = {};
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  pages["Needs you"] = (await vite.ssrLoadModule("/src/pages/NeedsYou.tsx")).default;
  pages.Home = (await vite.ssrLoadModule("/src/pages/home/ForYou.tsx")).ForYou;
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => { vite.close(); dom.window.close(); });
beforeEach(() => { (merges = []), (refuse = null), (items = [pr()]); });

const wait = (ms = 30) => act(() => new Promise((r) => setTimeout(r, ms)));
const byText = (text: string, root: ParentNode = document) => [...root.querySelectorAll("button")].find((b) => b.textContent?.trim() === text)!;
const dialog = () => document.querySelector('[role="dialog"]');
// A press of a key on a button is a click with no `detail`; the mouse's count the clicks.
const click = (el: Element, detail = 0) => act(async () => void el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, detail })));
const key = (k: string) => act(async () => void (document.activeElement ?? document.body).dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true })));
/** The list changed on the server: the page reads it again. */
const changed = async (now: NeedsYouItem[]) => {
  items = now;
  await act(async () => stream.onmessage!({ data: JSON.stringify({ type: "resync" }) }));
  await wait();
};
async function open(page: string) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter as any, { initialEntries: ["/needs-you"] }, h(pages[page] as any))));
  await wait();
  return { div, merge: () => byText("Merge", div), unmount: () => act(() => { root.unmount(); div.remove(); }) };
}

test("the confirm names the method and where it goes, for a pull request and for a plan kept in Loft", () => {
  assert.deepEqual(mergeWords(pr()), { title: "Merge into main?", what: "Squash and merge, on GitHub.", confirm: "Confirm squash" });
  assert.equal(mergeWords(pr({}, { method: "rebase" })).confirm, "Confirm rebase");
  assert.deepEqual(mergeWords(plan()), {
    title: "Merge into main in api and master in web?", what: "Create merge commit, in the Dev's clone. Your copy of the project isn't touched.", confirm: "Confirm merge",
  });
});

// jsdom has no layout, so the rule is checked by what lets a name with no place to break wrap: the class on its text.
test("the confirm breaks a long destination in its title too, instead of running past the edge", async () => {
  const into = "release_candidate_2027_first_quarter_storefront_and_kitchen";
  items = [pr({ branches: { from: "fix/login", into } }, { base: into })];
  const p = await open("Needs you");
  try {
    await click(p.merge());
    const named = [...dialog()!.querySelectorAll("*")].filter((e) => !e.children.length && e.textContent!.includes(into));
    assert.deepEqual(named.map((e) => e.textContent), [`Merge into ${into}?`, into], "the title and the branches");
    for (const e of named) assert.ok(e.classList.contains("[overflow-wrap:anywhere]"), e.outerHTML);
  } finally {
    p.unmount();
  }
});

test("a Merge is offered still only for the same commit, method and branches", () => {
  assert.ok(stillOffered(pr(), [plan(), pr({ reason: "Ready to merge, 4 checks passed." })]));
  for (const now of [[], [pr({ id: "pr:pr1:def" })], [pr({}, { base: "release" })], [pr({}, { method: "merge" })], [pr({ branches: { from: "fix/login", into: "release" } })]]) assert.equal(stillOffered(pr(), now), false);
});

for (const page of ["Needs you", "Home"]) {
  test(`${page}: the card shows both branches, and Merge asks before it merges, for a PR and a local Delivery`, async () => {
    for (const [item, into, confirm] of [[pr(), "main", "Confirm squash"], [plan(), "main in api and master in web", "Confirm merge"]] as const) {
      merges = [];
      items = [item];
      const p = await open(page);
      try {
        const line = p.div.textContent!;
        assert.ok(line.includes(`${item.branches!.from}into${into}`), line);
        assert.equal([...p.div.querySelectorAll("details")].some((d) => d.textContent!.includes(`${item.branches!.from}into`)), false, "not behind Details");
        await click(p.merge());
        assert.equal(dialog()!.getAttribute("aria-label"), `Merge into ${into}?`);
        await click(byText("Cancel", dialog()!));
        assert.equal(dialog(), null);
        assert.deepEqual(merges, [], "neither Merge nor Cancel merges");
        await click(p.merge());
        await click(byText(confirm, dialog()!));
        await wait();
        assert.deepEqual(merges, [{ url: item.actions[0].path, body: item.actions[0].body }]);
        assert.equal(dialog(), null, "it closes once merged");
      } finally {
        p.unmount();
      }
    }
  });

  test(`${page}: a double click on Merge neither confirms nor closes the confirm`, async () => {
    const p = await open(page);
    try {
      await click(p.merge(), 1);
      // The second click lands on whatever is under the pointer by then.
      await click(byText("Confirm squash", dialog()!), 2);
      await click(dialog()!.previousElementSibling!, 2);
      assert.ok(dialog(), "still open");
      assert.deepEqual(merges, []);
      await wait(520);
      await click(byText("Confirm squash", dialog()!), 1);
      await wait();
      assert.equal(merges.length, 1, "a click of its own confirms");
    } finally {
      p.unmount();
    }
  });

  test(`${page}: by the keyboard, Esc cancels, and Tab reaches Cancel then Confirm`, async () => {
    const p = await open(page);
    try {
      p.merge().focus();
      await click(p.merge());
      assert.ok(dialog()!.contains(document.activeElement), "the focus is in it");
      assert.notEqual(document.activeElement, byText("Confirm squash"), "Enter held down on Merge doesn't confirm");
      const reach = [...dialog()!.querySelectorAll<HTMLElement>("button:not([disabled])")].filter((b) => b.tabIndex >= 0);
      assert.deepEqual(reach.map((b) => b.textContent), ["Cancel", "Confirm squash"]);
      await key("Escape");
      assert.equal(dialog(), null);
      assert.equal(document.activeElement, p.merge(), "back on Merge");
      assert.deepEqual(merges, []);
      await click(p.merge());
      byText("Confirm squash").focus();
      await click(byText("Confirm squash"));
      await wait();
      assert.equal(merges.length, 1);
    } finally {
      p.unmount();
    }
  });

  test(`${page}: a new commit, or a PR no longer ready, while it's open: Confirm is off and says why`, async () => {
    for (const now of [[pr({ id: "pr:pr1:def" }, { sha: "def" })], []]) {
      items = [pr()];
      const p = await open(page);
      try {
        await click(p.merge());
        await changed(now);
        assert.match(dialog()!.textContent!, /It changed or isn't ready to merge any more, so nothing was merged\./);
        assert.equal(byText("Confirm squash", dialog()!).disabled, true);
        await click(byText("Confirm squash", dialog()!));
        assert.deepEqual(merges, []);
        await click(byText("Cancel", dialog()!));
        assert.equal(dialog(), null);
      } finally {
        p.unmount();
      }
    }
  });

  test(`${page}: the server's refusal stays on screen, though the item leaves the list`, async () => {
    const p = await open(page);
    try {
      await click(p.merge());
      refuse = "The pull request changed since you saw it. Check it again before merging.";
      items = [];
      await click(byText("Confirm squash", dialog()!));
      await wait();
      assert.match(dialog()!.textContent!, /The pull request changed since you saw it\. Check it again before merging\./);
      assert.equal(byText("Confirm squash", dialog()!).disabled, true, "what it had on screen isn't offered any more");
      assert.equal(merges.length, 1);
    } finally {
      p.unmount();
    }
  });
}
