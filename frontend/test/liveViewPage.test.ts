// The Live view in jsdom (#982): one team with a card in each state, kept live, and the Settings switch that offers it.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "CustomEvent", "localStorage", "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
const matchMedia = (query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} });
Object.assign(dom.window, { matchMedia });
Object.assign(globalThis, { matchMedia, EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

const at = new Date(Date.now() - 12 * 60_000).toISOString();
const asked = new Date(Date.now() - 5 * 60_000).toISOString();
const agent = (id: string, over: object = {}) => ({ id, name: id, project: "loft", group: "loft", role: "dev", avatar: { svg: "<svg/>" }, status: "idle", status_text: "", last_run_at: at, interval_minutes: 0, ...over });
const AGENTS = [
  agent("Lead", { role: "lead", status_text: "Planning" }),
  agent("Idler", { status_text: "Done for now" }),
  agent("Asker", { status: "waiting", status_text: "Needs Bash permission" }),
  agent("Builder", { running: true, status: "running", status_text: "Building #982" }),
  agent("Waiter", { running: true, status: "running", waiting_on: ["CI"], status_text: "Waiting on CI" }),
  agent("Outsider", { group: "acme" }),
];
let showLiveView = false;
let showSimulator = false;
globalThis.fetch = (async (url: string) => {
  if (url.includes("/api/agents")) return new Response(JSON.stringify(AGENTS));
  if (url.includes("/api/permissions")) return new Response(JSON.stringify([{ id: "p1", agent_id: "Asker", source: "prompt", tool_name: "Bash", input: {}, reason: "", rule: "", status: "pending", created_at: asked }]));
  if (url.includes("/api/settings")) return new Response(JSON.stringify({ settings: { show_live_view: showLiveView, show_simulator: showSimulator } }));
  if (url.includes("/api/info")) return new Response(JSON.stringify({ platform: "macos", features: ["simulator"] }));
  return new Promise(() => {});
}) as typeof fetch;

let vite: ViteDevServer;
let mod: (path: string) => Promise<Record<string, any>>;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  mod = (p) => vite.ssrLoadModule(p);
});
after(() => { vite.close(); dom.window.close(); });

const settle = () => act(() => new Promise((r) => setTimeout(r, 100)));
async function render(node: (MemoryRouter: any) => ReactNode) {
  const { createRoot } = await import("react-dom/client");
  const { MemoryRouter } = await mod("/test/withRouter.ts");
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(node(MemoryRouter)));
  await settle();
  return { div, done: () => { act(() => root.unmount()); div.remove(); } };
}

test("one team: the Lead as the hub and a card in each state, in order, Idle dimmed, each opening its chat", async () => {
  localStorage.clear();
  const { default: LiveViewPage } = await mod("/src/pages/LiveView.tsx");
  const { div, done } = await render((R) => h(R, null, h(LiveViewPage)));
  try {
    const hub = div.querySelector('a[aria-label^="Lead, Lead"]')!;
    assert.ok(hub, "the Lead is the hub");
    assert.equal(hub.getAttribute("href"), "/agents/Lead");
    // From sm up the hub is a column: its text takes the card's width, so a long Lead name truncates and the status
    // line clamps inside the card instead of sizing the block to its text (min-w-0 does nothing on a column's cross axis).
    assert.match(hub.querySelector(".eyebrow")!.parentElement!.className, /(^| )sm:w-full( |$)/);
    const cards = [...div.querySelectorAll("li a")];
    assert.deepEqual(cards.map((c) => c.getAttribute("data-state")), ["needs_you", "working", "waiting", "idle"]);
    assert.deepEqual(cards.map((c) => c.getAttribute("href")), ["/agents/Asker", "/agents/Builder", "/agents/Waiter", "/agents/Idler"]);
    assert.match(cards[0].textContent!, /Needs you.*5m.*Needs Bash permission/, "since the ask, not the run");
    assert.match(cards[1].textContent!, /Working.*Building #982/);
    assert.match(cards[2].textContent!, /Waiting/);
    assert.doesNotMatch(cards[3].textContent!, /\d+m/, "an Idle card has no since: when its run ended isn't known");
    assert.ok(cards[3].className.includes("opacity-50") && !cards[0].className.includes("opacity-50"), "only Idle is dimmed");
    assert.ok(!div.textContent!.includes("Outsider"), "only the picked team");

    // Live: an agent starting a run moves up without a reload.
    const { agentsList } = await mod("/src/hooks/lists.ts");
    act(() => agentsList.set((as: any[]) => as.map((a) => (a.id === "Idler" ? { ...a, running: true, status: "running", status_text: "Picked up #983" } : a))));
    await settle();
    const now = [...div.querySelectorAll("li a")];
    assert.deepEqual(now.map((c) => c.getAttribute("href")), ["/agents/Asker", "/agents/Builder", "/agents/Idler", "/agents/Waiter"]);
    assert.match(now[2].textContent!, /Working.*Picked up #983/);

    // Chips: only Needs you carries a status colour; Waiting is neutral with a hollow dot.
    assert.match(cards[0].querySelector(".chip")!.className, /text-warn/);
    assert.doesNotMatch(cards[2].querySelector(".chip")!.className, /text-(warn|info|bad|good)/);

    // The switcher: a menu of the teams with their agent counts and a check on the current one.
    const button = div.querySelector('button[aria-label^="Team:"]') as HTMLElement;
    assert.equal(button.getAttribute("aria-label"), "Team: loft");
    act(() => button.click());
    const items = [...div.querySelectorAll('[role="menuitemradio"]')] as HTMLElement[];
    assert.deepEqual(items.map((i) => [i.textContent, i.getAttribute("aria-checked")]), [["acme1", "false"], ["loft5", "true"]]);
    act(() => items[0].click());
    assert.equal(div.querySelector('[role="menu"]'), null, "the menu closes on a pick");
    assert.match(div.querySelector('section[aria-label="Team"]')!.textContent!, /acme.*No Lead · 1 agent/);
    assert.equal(localStorage.getItem("loft:live-view-team"), "acme");

    // On a phone the grid's one column is minmax(0,1fr), not sized to its content: a long team, Lead or status line
    // then truncates inside the hub and the cards instead of scrolling the page sideways (jsdom has no layout).
    const grid = div.querySelector('section[aria-label="Team"]')!.parentElement!;
    assert.match(grid.className, /(^| )grid-cols-\[minmax\(0,1fr\)\]( |$)/);
    assert.match(div.querySelector('section[aria-label="Team"] .eyebrow')!.parentElement!.className, /(^| )sm:w-full( |$)/, "the no-Lead hub's name too");
  } finally {
    done();
  }
});

for (const on of [false, true]) {
  test(`with the setting ${on ? "on" : "off"}, the navbar ${on ? "shows" : "has no"} Live view and /live ${on ? "opens it" : "isn't offered"}`, async () => {
    showLiveView = on;
    const { default: App } = await mod("/src/App.tsx");
    const { div, done } = await render((R) => h(R, { initialEntries: ["/live"] }, h(App)));
    try {
      assert.equal(!!div.querySelector('header a[aria-label="Live view"]'), on);
      // The only two-word tab: it never wraps to "Live / view" when the bar is tight (jsdom has no layout).
      if (on) assert.match(div.querySelector('header a[aria-label="Live view"]')!.className, /(^| )whitespace-nowrap( |$)/);
      // Its page open, the tab is one the nav's sliding pill finds, as every other tab is.
      if (on) assert.ok(div.querySelector('header a[aria-label="Live view"]')!.hasAttribute("data-tab"));
      assert.equal(!!div.querySelector("main h1")?.textContent?.includes("Live view"), on);
      if (!on) assert.ok(!div.querySelector("main h1")?.textContent?.includes("Live view") && div.querySelector('[aria-label="Live work"]'), "/live goes Home");
    } finally {
      done();
    }
  });
}

test("with Live view and Simulator both on, the tab labels hide below lg and the bar tightens below 27rem, so six tabs fit a tablet's and a phone's bar", async () => {
  const labels = async (sim: boolean) => {
    showLiveView = true;
    showSimulator = sim;
    const { default: App } = await mod("/src/App.tsx");
    const { div, done } = await render((R) => h(R, { initialEntries: ["/live"] }, h(App)));
    try {
      const tabs = [...div.querySelectorAll("header nav a[data-tab]")];
      // And the bar tightens at 27rem instead of 24rem, so six icons fit a 390 px phone with a permission pending.
      const tight = (c: string) => [...c.matchAll(/max-\[(\d+)rem\]:px-1(\.5)?( |$)/g)].map((m) => m[1]).join(",");
      return [tabs.map((t) => t.getAttribute("aria-label")), [...new Set(tabs.map((t) => t.querySelector("span:last-child")!.className))], [...new Set(tabs.map((t) => tight(t.className)))], div.querySelector("header nav")!.className.match(/max-\[(\d+)rem\]:gap-0/)?.[1]];
    } finally {
      done();
      showSimulator = false;
    }
  };
  assert.deepEqual(await labels(true), [["Projects", "Agents", "Issues", "Saved", "Live view", "Simulator"], ["max-lg:hidden"], ["27,24"], "27"]);
  assert.deepEqual(await labels(false), [["Projects", "Agents", "Issues", "Saved", "Live view"], ["max-md:hidden"], ["24"], "24"], "five tabs keep main's breakpoints");
});

test("the Settings switch shows and hides Home's Open live view link as it saves", async () => {
  const { SETTINGS_SAVED } = await mod("/src/pages/Settings.tsx");
  const { useNavSetting } = await mod("/src/hooks/useNavSetting.ts");
  const { LiveWork } = await mod("/src/pages/home/LiveWork.tsx");
  showLiveView = false;
  function Probe() {
    return h("span", { id: "probe" }, useNavSetting("show_live_view") ? "on" : "off");
  }
  const { div, done } = await render((R) => h(R, null, h(Probe), h(LiveWork)));
  try {
    assert.equal(div.querySelector("#probe")!.textContent, "off");
    assert.equal(div.querySelector('a[href="/live"]'), null, "no Open live view while it's off");
    act(() => window.dispatchEvent(new CustomEvent(SETTINGS_SAVED, { detail: { show_live_view: true } })));
    assert.equal(div.querySelector("#probe")!.textContent, "on");
    assert.equal(div.querySelector('a[href="/live"]')!.textContent, "Open live view");
  } finally {
    done();
  }
});
