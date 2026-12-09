// The html Component in a chat reply (#1145): an agent placed it with `show`, and Chat draws it from the message's
// meta instead of printing its text version.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia", "KeyboardEvent", "MessageEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

let vite: ViteDevServer;
let MessageRow: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MessageRow } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const dev = { id: "dev", name: "Loft Dev", avatar: { svg: "" }, role: "dev", project: "loft" };
const noop = () => {};

/** A reply whose text ends with each Component's text version, as the backend stores it. */
function reply(text: string, components: { name: string; data: object; text: string }[]) {
  const content = [text, ...components.map((c) => c.text)].filter(Boolean).join("\n\n");
  return { id: 1, agent_id: "dev", role: "assistant", kind: "text", content, meta: { components }, created_at: "2026-12-09T14:14:00Z" };
}

function draw(m: object) {
  const div = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(div).render(h(MemoryRouter, null, h(MessageRow, { m, agent: dev, agents: [dev], grill: null, onClearWith: async () => {}, onReply: noop, onCopy: noop, onJump: noop }))));
  return div;
}

const html = (data: object, text = "TEXT VERSION") => ({ name: "html", data, text });
const deploys = { title: "Deploys this week", html: '<div id="chart">bars</div><script>parent.document.title = "pwned"</script>', text: "23 deploys." };
const frame = (div: Element) => div.querySelector("iframe") as HTMLIFrameElement;
const box = (div: Element) => frame(div).parentElement as HTMLElement;
/** The frame reports its content's height, as its script does from inside. */
const report = (f: HTMLIFrameElement, height: unknown, source: unknown = f.contentWindow) =>
  act(() => window.dispatchEvent(new MessageEvent("message", { data: { height }, source: source as Window })));

test("html is drawn in a frame sandboxed without same-origin, with Loft's tokens first and the agent's HTML after", () => {
  const div = draw(reply("This week's deploys, drawn my own way:", [html(deploys)]));
  assert.ok(!div.textContent!.includes("TEXT VERSION"), "the text version isn't printed");
  const f = frame(div);
  assert.equal(f.getAttribute("sandbox"), "allow-scripts", "scripts only: no allow-same-origin, no top navigation, no popups");
  assert.equal(f.getAttribute("title"), "Deploys this week, HTML from Loft Dev");
  const doc = f.getAttribute("srcdoc")!;
  for (const t of ["--color-ink-950: #08090a", "--color-fg: #eceae4", "--color-accent: #c8f26d", "--font-sans:", "--font-mono:"]) assert.ok(doc.includes(t), t);
  assert.ok(doc.indexOf("--color-accent") < doc.indexOf("<body>"), "the tokens come first, so the agent's styles win");
  assert.match(doc, /color-scheme:dark\}html,body\{margin:0;background:transparent;color:var\(--color-fg\);font:14px\/1\.5 var\(--font-sans\)\}/, "a dark, transparent plain base");
  assert.ok(doc.endsWith(`<body>${deploys.html}</body></html>`), "the agent's HTML as sent");
  assert.equal(document.title, "", "its script never ran in Loft's page");
  // Head line: icon, title, the HTML mark, Open full; Open full comes before the frame for the keyboard.
  const head = div.querySelector(".rounded-2xl.border-line-strong")!.firstElementChild!;
  assert.ok(head.querySelector("svg.lucide-app-window"));
  assert.equal(head.textContent, "Deploys this weekHTMLOpen full");
  const open = head.querySelector("button")!;
  assert.ok(open.classList.contains("msg-act"));
  assert.ok(open.compareDocumentPosition(f) & Node.DOCUMENT_POSITION_FOLLOWING);
  // Until the frame reports its height: a skeleton, and the frame out of sight.
  assert.ok(div.querySelector("[data-skeleton]"));
  assert.equal(f.tabIndex, -1);
});

test("the frame takes the height its content reports, 48px at least, and only from its own messages", () => {
  const div = draw(reply("", [html(deploys)]));
  const f = frame(div);
  report(f, 300, window);
  report(f, "300");
  assert.ok(div.querySelector("[data-skeleton]"), "a message from elsewhere, or without a number, changes nothing");
  report(f, 300);
  assert.equal(div.querySelector("[data-skeleton]"), null);
  assert.equal(box(div).style.height, "300px");
  assert.equal(f.style.height, "300px");
  assert.equal(div.querySelector("[data-fade]"), null, "under the limit: no fade");
  report(f, 0);
  assert.equal(box(div).style.height, "48px", "HTML that draws nothing keeps 48px");
  report(f, 150_000);
  assert.equal(f.style.height, "20000px", "content sized with vh grows with its frame: clamped at 20000px");
});

test("taller than the limit it's cut with a fade and Open full, which shows the whole frame in a page dialog", () => {
  const div = draw(reply("", [html(deploys)]));
  const f = frame(div);
  report(f, 1200);
  const cap = Math.min(560, Math.round(window.innerHeight * 0.7));
  assert.equal(box(div).style.height, `${cap}px`, "cut at 70% of the window, 560px at most");
  assert.equal(f.style.height, "1200px", "the frame keeps its full height: nothing scrolls inside it");
  const fade = div.querySelector("[data-fade]")!;
  assert.match(fade.className, /h-\[88px\].*to-ink-900/);
  const more = fade.querySelector("button")!;
  assert.equal(more.textContent, "Open full");
  more.focus();
  act(() => more.click());
  const dialog = document.querySelector('[role="dialog"]')!;
  assert.equal(dialog.getAttribute("aria-label"), "Deploys this week, HTML from Loft Dev");
  assert.match(dialog.className, /sm:max-w-\[960px\]/, "Dialog size page");
  assert.equal(dialog.querySelector(".chip")!.textContent, "HTML");
  const big = dialog.querySelector("iframe")!;
  assert.equal(big.getAttribute("sandbox"), "allow-scripts");
  report(big, 1200);
  assert.equal((big.parentElement as HTMLElement).style.height, "1200px", "in the dialog, the whole frame");
  act(() => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  assert.equal(document.querySelector('[role="dialog"]'), null, "Esc closes it");
  assert.equal(document.activeElement, more, "focus returns to Open full");
});

test("without a title the head line reads HTML, with no mark", () => {
  const div = draw(reply("", [html({ html: "<p>hi</p>", text: "Hi." })]));
  assert.equal(div.querySelector(".rounded-2xl.border-line-strong")!.firstElementChild!.textContent, "HTMLOpen full");
  assert.equal(frame(div).getAttribute("title"), "HTML, HTML from Loft Dev");
});

test("a frame that never reports its height shows at 240px after 2 s", async () => {
  const div = draw(reply("", [html(deploys)]));
  await act(() => new Promise((r) => setTimeout(r, 2100)));
  assert.equal(div.querySelector("[data-skeleton]"), null);
  assert.equal(box(div).style.height, "240px");
});

test("html the web can't draw shows its text version as chat text", () => {
  const div = draw(reply("Here:", [html({ html: 3, text: "x" }, "**Deploys**\n\n23 deploys.")]));
  assert.equal(div.querySelector("iframe"), null);
  assert.match(div.querySelector(".prose-chat")!.textContent!, /Here:\s*Deploys\s*23 deploys\./);
});
