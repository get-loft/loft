// HTML previews in a UI grill round (#1176, decided in its UI grill: #1178): the Designer's mockup is fetched from its
// uploads and drawn in the html Component's sealed frame, laid out at its design width and scaled to fit, cut and faded
// on a question, two across on options; Open full shows it at real width, scaled to fit a narrower window, with a mark.
// A past round draws no frames: its HTML previews are links.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia", "KeyboardEvent", "MessageEvent", "CustomEvent", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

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

const message = { id: 1, agent_id: "designer", role: "assistant", kind: "text", content: "**Round 1**", created_at: "2026-12-10T10:00:00Z" };
/** A round already sent, as its chat message carries it. */
const past = (q: object) => ({ ...message, meta: { grill: { session_id: "s1", role: "round", round: 1, topic: "Home", questions: [q] } } });
const question = (extra: object) => ({ id: "q1", text: "Which home?", recommendation: "A", options: ["A", "B", "C"], ...extra });

async function settle() {
  await act(async () => new Promise((r) => setTimeout(r, 0)));
}
async function draw(m: object, session: object | null = null) {
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(h(GrillRound, { m, agentId: "designer", session })));
  // The pages arrive.
  await settle();
  return div;
}
/** The round waiting for answers: the live session feeds its question. */
function drawOpen(q: object) {
  const live = { kind: "single_choice", state: "open", ...q };
  return draw(past(q), { session_id: "s1", round: 1, state: "active", waiting: false, topic: "Home", questions: [live] });
}
const frames = (el: Element) => [...el.querySelectorAll("iframe")] as HTMLIFrameElement[];
/** The frame's box inside a thumbnail: laid out at the design width, scaled. */
const layout = (f: HTMLIFrameElement) => f.closest("[inert]") as HTMLElement;
/** The thumbnail around a frame. */
const thumb = (f: HTMLIFrameElement) => f.closest("[data-html-preview]") as HTMLElement;
/** The frame reports its content's height, as its own script does in a browser. */
async function report(f: HTMLIFrameElement, height: number) {
  await act(async () => window.dispatchEvent(new dom.window.MessageEvent("message", { data: { height }, source: f.contentWindow })));
}
async function click(el: Element) {
  await act(async () => (el as HTMLElement).click());
  await settle();
}
const viewer = () => document.querySelector('[role="dialog"]') as HTMLElement;
async function closeViewer() {
  await click(viewer().querySelector('button[aria-label="Close"]')!);
}

test("in the open round, the question's and option A's HTML previews draw in sealed frames at the design width, scaled to the box", async () => {
  column = 600;
  const div = await drawOpen(question({ html_preview: HOME, option_html_previews: [A, null, null], option_previews: [null, B, null] }));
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
    assert.ok(thumb(f).className.includes("overflow-hidden"), "the 1440px layout never scrolls the round sideways");
    assert.ok(thumb(f).className.includes("bg-ink-900"), "on an ink-900 box");
  }
  const own = thumb(fs[0]);
  for (const c of ["border-line", "rounded-lg"]) assert.ok(own.className.includes(c), c);
  assert.equal(div.querySelector(`img[src$="${B}"]`)?.tagName, "IMG", "an image preview is still an image");
  assert.ok(own.querySelector("button[aria-label=\"Open question 1's preview full screen\"]"), "a button over the frame opens it");
});

test("a phone mockup is laid out at 390, never scaled up, centred on a box as wide as the question; on a phone a desktop one scales to fit", async () => {
  column = 600;
  let div = await drawOpen(question({ html_preview: HOME, preview_width: 390 }));
  let box = layout(frames(div)[0]);
  assert.equal(box.style.width, "390px");
  assert.equal(box.style.transform, "scale(1)", "a 390 page in a wider box stays at its size");
  assert.equal(box.style.left, `${(600 - 390) / 2}px`, "centred");
  assert.equal(thumb(frames(div)[0]).style.maxWidth, "", "the box is as wide as the question");

  column = 330;
  div = await drawOpen(question({ html_preview: HOME }));
  box = layout(frames(div)[0]);
  assert.equal(box.style.transform, `scale(${330 / 1440})`);
  assert.equal(box.style.left, "0px");
  column = 600;
});

test("a question preview shows a skeleton until it's measured, then is cut at 320px with a fade and Open full; a short one shows whole", async () => {
  column = 600;
  let div = await drawOpen(question({ html_preview: HOME }));
  let f = frames(div)[0];
  assert.ok(thumb(f).querySelector("[data-skeleton].absolute.inset-0"), "a skeleton the size of the box while it loads");
  // 2000px tall at 600/1440 is 833px: cut.
  await report(f, 2000);
  let box = thumb(f);
  assert.equal(box.querySelector(":scope > [data-skeleton]"), null);
  assert.equal(box.style.height, "320px");
  const fade = box.querySelector("[data-fade]") as HTMLElement;
  assert.ok(fade, "a cut preview fades");
  for (const c of ["h-[88px]", "to-ink-900", "justify-center"]) assert.ok(fade.className.includes(c), c);
  const openFull = fade.querySelector("button.btn")!;
  assert.equal(openFull.textContent, "Open full");
  await click(openFull);
  assert.equal(viewer().getAttribute("aria-label"), "Question 1", "Open full opens the viewer");
  await closeViewer();

  // 300px tall is 125px: whole, with no fade or button, and a click still opens it.
  div = await drawOpen(question({ html_preview: HOME }));
  f = frames(div)[0];
  await report(f, 300);
  box = thumb(f);
  assert.equal(box.style.height, `${Math.round(300 * (600 / 1440))}px`);
  assert.equal(box.querySelector("[data-fade]"), null);
  assert.equal([...box.querySelectorAll("button")].filter((b) => b.textContent === "Open full").length, 0);
  await click(box.querySelector("button[aria-label=\"Open question 1's preview full screen\"]")!);
  assert.ok(viewer());
  await closeViewer();
});

test("options with an HTML preview go two across (one per row on a phone), the preview above the label; image-only options keep 144px cards", async () => {
  const div = await drawOpen(question({ option_html_previews: [A, null, null], option_previews: [null, B, null] }));
  const group = div.querySelector('[role="group"]') as HTMLElement;
  for (const c of ["grid", "grid-cols-2", "max-md:grid-cols-1"]) assert.ok(group.className.split(" ").includes(c), c);
  const cards = [...group.children] as HTMLElement[];
  assert.equal(cards.length, 3);
  for (const card of cards) assert.ok(!card.className.includes("w-36"), card.className);
  // Option A: its preview on top, cut at 60% of the card's width, then the label.
  const [preview, label] = [...cards[0].children] as HTMLElement[];
  assert.ok(preview.matches("[data-html-preview]"), "the preview comes first");
  for (const c of ["aspect-[5/3]", "border-b", "border-line"]) assert.ok(preview.className.includes(c), c);
  assert.equal(preview.querySelector("[data-fade]"), null, "no fade on an option");
  assert.equal(label.textContent, "A");
  // Option B's image fills the same space; option C is all label.
  assert.ok((cards[1].firstElementChild as HTMLElement).className.includes("aspect-[5/3]"));
  assert.equal(cards[2].children.length, 1);
  // The label picks the answer; the preview opens the viewer at that option.
  await click(label);
  assert.equal(label.getAttribute("aria-pressed"), "true");
  assert.equal(viewer(), null, "picking doesn't open the viewer");
  await click(preview.querySelector("button[aria-label=\"Open option A's preview full screen\"]")!);
  assert.equal(viewer().getAttribute("aria-label"), "Question 1 · A");
  await closeViewer();

  const images = await drawOpen(question({ option_previews: [B, null, null] }));
  const imageGroup = images.querySelector('[role="group"]') as HTMLElement;
  assert.ok(imageGroup.className.includes("flex-wrap") && !imageGroup.className.includes("grid"));
  assert.ok((imageGroup.firstElementChild as HTMLElement).className.includes("w-36"), "image previews stay as they were");
});

test("Open full shows the page at its real width with a width mark; on a narrower window it scales to fit and says by how much", async () => {
  const wide = (w: number) => Object.defineProperty(dom.window, "innerWidth", { configurable: true, value: w });
  wide(1474);
  let div = await drawOpen(question({ html_preview: HOME, option_html_previews: [A, null, null], option_previews: [null, B, null] }));
  await click(div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]")!);
  let v = viewer();
  assert.equal(v.querySelector("[data-width-mark]")!.textContent, "1440 wide", "fits the window: real size");
  let full = v.querySelector("[data-html-full]") as HTMLElement;
  assert.equal(full.style.width, "1440px");
  const f = full.querySelector("iframe")!;
  assert.equal(f.getAttribute("sandbox"), SANDBOX);
  assert.equal(f.closest("[inert]"), null, "live: the user can try its hover and focus");
  // The mark comes after the caption and the count.
  const caption = (v.firstElementChild as HTMLElement).firstElementChild as HTMLElement;
  assert.equal(caption.textContent, "Question 1" + "1 / 3" + "1440 wide");
  // The page has a 16px gutter on its box; its arrows sit in the top bar, not over its edges.
  const area = full.parentElement!.parentElement as HTMLElement;
  assert.ok(area.className.includes("px-4"), area.className);
  for (const c of ["rounded-lg", "border-line", "bg-ink-900", "overflow-auto"]) assert.ok(full.parentElement!.className.includes(c), c);
  const bar = v.firstElementChild as HTMLElement;
  assert.ok(bar.querySelector('button[aria-label="Previous image"]') && bar.querySelector('button[aria-label="Next image"]'), "arrows in the top bar");
  assert.equal(area.querySelector('button[aria-label="Next image"]'), null, "none over the page");
  // The frame reports its height: the box takes the scaled height, so the viewer scrolls down a tall page.
  await report(f, 1800);
  assert.equal(full.style.height, "1800px");
  // Flipping on: option A's page, then option B's image, which has no mark and keeps its arrows beside it.
  const next = () => click(viewer().querySelector('button[aria-label="Next image"]')!);
  await next();
  assert.ok(viewer().querySelector("iframe")!.getAttribute("srcdoc")!.includes("Variant A"));
  await next();
  v = viewer();
  assert.equal(v.querySelector("iframe"), null);
  assert.equal(v.querySelector("[data-width-mark]"), null);
  const img = v.querySelector(`img[src$="${B}"]`)!.parentElement as HTMLElement;
  assert.ok(img.querySelector('button[aria-label="Next image"]'));
  await closeViewer();

  // A 1024px window: the 1440 page is shrunk to fit, without sideways scroll.
  wide(1024);
  div = await drawOpen(question({ html_preview: HOME }));
  await click(div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]")!);
  v = viewer();
  const scale = (1024 - 34) / 1440;
  assert.equal(v.querySelector("[data-width-mark]")!.textContent, `1440 wide · shown at ${Math.round(scale * 100)}%`);
  full = v.querySelector("[data-html-full]") as HTMLElement;
  assert.equal(full.style.width, `${1440 * scale}px`);
  assert.equal((full.firstElementChild as HTMLElement).style.width, "1440px", "laid out at its real width");
  assert.equal((full.firstElementChild as HTMLElement).style.transform, `scale(${scale})`);
  await report(full.querySelector("iframe")!, 1000);
  assert.equal(full.style.height, `${1000 * scale}px`, "as tall as the shrunk page");
  // Resizing the window updates it.
  wide(390);
  await act(async () => window.dispatchEvent(new dom.window.Event("resize")));
  assert.equal(v.querySelector("[data-width-mark]")!.textContent, "1440 wide · shown at 25%");
  await closeViewer();

  // A phone mockup on a phone fits as is.
  div = await drawOpen(question({ html_preview: HOME, preview_width: 390 }));
  await click(div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]")!);
  assert.equal(viewer().querySelector("[data-width-mark]")!.textContent, "390 wide · shown at 91%");
  await closeViewer();
  wide(1024);
});

test("a past round draws no frames: its HTML previews are msg-act links that open them full; image previews keep their thumbnails", async () => {
  const div = await draw(past(question({ html_preview: HOME, option_html_previews: [A, null, null], option_previews: [null, B, null] })));
  assert.equal(frames(div).length, 0, "no live frames");
  assert.equal(div.querySelector("[data-html-preview]"), null);
  const own = div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]") as HTMLElement;
  const optionA = div.querySelector("button[aria-label=\"Open option A's preview full screen\"]") as HTMLElement;
  for (const [link, text] of [[own, "Preview"], [optionA, "A"]] as const) {
    assert.ok(link.className.split(" ").includes("msg-act"), link.className);
    assert.equal(link.textContent, text);
    assert.ok(link.querySelector("svg.lucide-app-window"), "the AppWindow icon");
  }
  assert.ok(div.querySelector(`img[src$="${B}"]`), "option B's image keeps its thumbnail");
  await click(optionA);
  const v = viewer();
  assert.equal(v.getAttribute("aria-label"), "Question 1 · A");
  assert.ok(v.querySelector("iframe")!.getAttribute("srcdoc")!.includes("Variant A"), "full, with a live frame");
  assert.equal(v.querySelector("[data-width-mark]")!.textContent!.startsWith("1440 wide"), true);
  await closeViewer();
});

test("an HTML preview whose file is gone is hidden in the round and says so full screen; a round from an older Loft is unchanged", async () => {
  const GONE = "44444444-4444-4444-8444-444444444444.html";
  let div = await drawOpen(question({ html_preview: GONE }));
  assert.equal(frames(div).length, 0);
  assert.equal(div.querySelector("[data-html-preview]"), null);
  // In a past round its link still opens the viewer, which says it's gone.
  div = await draw(past(question({ html_preview: GONE })));
  await click(div.querySelector("button[aria-label=\"Open question 1's preview full screen\"]")!);
  assert.ok(viewer().textContent!.includes("This preview is no longer available"));
  await closeViewer();
  div = await draw(past(question({ preview: B })));
  assert.equal(frames(div).length, 0);
  assert.ok(div.querySelector(`img[src$="${B}"]`));
});
