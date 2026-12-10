// HTML previews in a UI grill round (#1176): the Designer's mockup is fetched from its uploads and drawn in the html
// Component's sealed frame, laid out at its design width and scaled to fit; Open full shows it at real width.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia", "KeyboardEvent", "MessageEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

/** The width every box measures: the round's column on a desktop (600) or on a phone (330). */
let column = 600;
Object.defineProperty(dom.window.HTMLElement.prototype, "clientWidth", { configurable: true, get: () => column });
Object.assign(globalThis, { ResizeObserver: class { observe() {} disconnect() {} }, EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

const pages: Record<string, string> = {};
const fetched: string[] = [];
Object.assign(globalThis, {
  fetch: async (url: string) => {
    fetched.push(url);
    const file = url.split("/").pop()!;
    return file in pages ? new Response(pages[file], { headers: { "content-type": "text/plain" } }) : new Response("", { status: 404 });
  },
});

let vite: ViteDevServer;
let GrillRound: (p: object) => ReactNode;
let SANDBOX: string;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ GrillRound } = await vite.ssrLoadModule("/src/pages/agents/GrillRound.tsx"));
  ({ SANDBOX } = await vite.ssrLoadModule("/src/pages/agents/HtmlComponent.tsx"));
});
after(() => vite.close());

const HOME = "11111111-1111-4111-8111-111111111111.html";
const A = "22222222-2222-4222-8222-222222222222.html";
const B = "33333333-3333-4333-8333-333333333333.png";
pages[HOME] = "<main>Home page</main>";
pages[A] = "<main>Variant A</main>";

/** A round already sent, as its chat message carries it. */
function round(q: object) {
  return { id: 1, agent_id: "designer", role: "assistant", kind: "text", content: "**Round 1**", meta: { grill: { session_id: "s1", role: "round", round: 1, topic: "Home", questions: [q] } }, created_at: "2026-12-10T10:00:00Z" };
}
const question = (extra: object) => ({ id: "q1", text: "Which home?", recommendation: "A", options: ["A", "B", "C"], ...extra });

async function draw(m: object) {
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(h(GrillRound, { m, agentId: "designer", session: null })));
  // The pages arrive.
  await act(async () => new Promise((r) => setTimeout(r, 0)));
  return div;
}
const frames = (el: Element) => [...el.querySelectorAll("iframe")] as HTMLIFrameElement[];
/** The frame's box inside a thumbnail: laid out at the design width, scaled. */
const layout = (f: HTMLIFrameElement) => f.closest("[inert]") as HTMLElement;

test("an HTML question preview and option previews draw in sealed frames at the design width, scaled to the column", async () => {
  column = 600;
  const div = await draw(round(question({ html_preview: HOME, option_html_previews: [A, null, null], option_previews: [null, B, null] })));
  assert.ok(fetched.includes(`/api/agents/designer/uploads/${HOME}`) && fetched.includes(`/api/agents/designer/uploads/${A}`), "fetched from the agent's uploads");
  const fs = frames(div);
  assert.equal(fs.length, 2, "the question's and option A's: option B is an image");
  for (const f of fs) assert.equal(f.getAttribute("sandbox"), SANDBOX, "exactly the html Component's sandbox: no same-origin");
  assert.equal(SANDBOX, "allow-scripts");
  assert.ok(fs[0].getAttribute("srcdoc")!.endsWith("<body><main>Home page</main></body></html>"));
  assert.ok(fs[1].getAttribute("srcdoc")!.endsWith("<body><main>Variant A</main></body></html>"));
  for (const f of fs) {
    const box = layout(f);
    assert.equal(box.style.width, "1440px", "laid out at 1440 when no width is given");
    assert.equal(box.style.transform, `scale(${600 / 1440})`, "scaled down to the box");
    assert.ok(box.parentElement!.className.includes("overflow-hidden"), "the 1440px layout never scrolls the round sideways");
  }
  assert.equal(div.querySelector(`img[src$="${B}"]`)?.tagName, "IMG", "an image preview is still an image");
  assert.ok(div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]"), "a button over the frame opens it");
});

test("a phone mockup is laid out at 390 and never scaled up; on a phone a desktop one scales to fit", async () => {
  column = 600;
  let div = await draw(round(question({ html_preview: HOME, preview_width: 390 })));
  let box = layout(frames(div)[0]);
  assert.equal(box.style.width, "390px");
  assert.equal(box.style.transform, "scale(1)", "a 390 page in a wider column stays at its size");
  assert.equal(box.parentElement!.style.maxWidth, "390px", "its box is no wider than the page");

  column = 330;
  div = await draw(round(question({ html_preview: HOME })));
  box = layout(frames(div)[0]);
  assert.equal(box.style.transform, `scale(${330 / 1440})`);
  column = 600;
});

test("Open full shows the HTML preview at its real width in the viewer, flipping to the image ones", async () => {
  const div = await draw(round(question({ html_preview: HOME, option_html_previews: [A, null, null], option_previews: [null, B, null], preview_width: 390 })));
  const open = div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]") as HTMLButtonElement;
  await act(async () => open.click());
  await act(async () => new Promise((r) => setTimeout(r, 0)));
  const viewer = document.querySelector('[role="dialog"]') as HTMLElement;
  assert.equal(viewer.getAttribute("aria-label"), "Question 1");
  const full = viewer.querySelector("[data-html-full]") as HTMLElement;
  assert.equal(full.style.width, "390px", "its real width, not scaled");
  const f = full.querySelector("iframe")!;
  assert.equal(f.getAttribute("sandbox"), SANDBOX);
  assert.equal(f.closest("[inert]"), null, "live: the user can try its hover and focus");
  // A page gets the window's full width, and its arrows sit in the top bar, not over its edges.
  const area = full.parentElement!.parentElement as HTMLElement;
  assert.ok(!area.className.includes("px-4"), area.className);
  const bar = viewer.firstElementChild as HTMLElement;
  assert.ok(bar.querySelector('button[aria-label="Previous image"]') && bar.querySelector('button[aria-label="Next image"]'), "arrows in the top bar");
  assert.equal(area.querySelector('button[aria-label="Next image"]'), null, "none over the page");
  // The next one is option A's page, then option B's image.
  const next = viewer.querySelector('button[aria-label="Next image"]') as HTMLButtonElement;
  await act(async () => next.click());
  await act(async () => new Promise((r) => setTimeout(r, 0)));
  assert.ok(viewer.querySelector("iframe")!.getAttribute("srcdoc")!.includes("Variant A"));
  await act(async () => next.click());
  assert.equal(viewer.querySelector("iframe"), null);
  assert.ok(viewer.querySelector(`img[src$="${B}"]`));
  // An image keeps its padding and its arrows beside it.
  const img = viewer.querySelector(`img[src$="${B}"]`)!.parentElement as HTMLElement;
  assert.ok(img.className.includes("px-4"));
  assert.ok(img.querySelector('button[aria-label="Next image"]'));
  assert.equal((viewer.firstElementChild as HTMLElement).querySelector('button[aria-label="Next image"]'), null);
});

test("an HTML preview whose file is gone is hidden, and a round from an older Loft is unchanged", async () => {
  let div = await draw(round(question({ html_preview: "44444444-4444-4444-8444-444444444444.html" })));
  assert.equal(frames(div).length, 0);
  assert.equal(div.querySelector("[data-html-preview]"), null);
  div = await draw(round(question({ preview: B })));
  assert.equal(frames(div).length, 0);
  assert.ok(div.querySelector(`img[src$="${B}"]`));
});
