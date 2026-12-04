// Settings: a field's label names its input, the (?) popover is outside the label, and "On this page" follows the scroll.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";

const dom = new JSDOM("<!doctype html><body></body>", { pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "FocusEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

let vite: ViteDevServer;
let SettingsField: any;
let keepPin: (pin: { id: string; top: number | null } | null, scrollTop: number) => { id: string; top: number | null } | null;
let settingsSections: (offers: object, inOrg: boolean) => (readonly [string, string])[];
let cardInView: (ids: string[], tops: Record<string, number | undefined>, line: number, atBottom: boolean, pinned: string | null) => string;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ SettingsField } = await vite.ssrLoadModule("/src/components/SettingsField.tsx"));
  ({ cardInView, keepPin, settingsSections } = await vite.ssrLoadModule("/src/lib/settingsSpy.ts"));
});
after(() => vite.close());

const click = (el: Element) => act(() => void el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })));

function render() {
  const host = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(host).render(createElement(SettingsField, { label: "SSH host", hint: "Short.", help: "The long version." }, (id: string) => createElement("input", { id }))));
  return host;
}

test("the label names the input, and the (?) is not inside the label", () => {
  const host = render();
  const input = host.querySelector("input")!;
  const label = host.querySelector("label")!;
  assert.equal(label.htmlFor, input.id);
  assert.equal(label.textContent, "SSH host");
  assert.equal(label.querySelector("button"), null);
  assert.equal(host.querySelector("button")?.getAttribute("aria-label"), "More about SSH host");
});

test("the (?) opens its popover, linked by aria-controls, and Esc and a tap elsewhere close it", () => {
  const host = render();
  const b = host.querySelector("button")!;
  assert.equal(b.getAttribute("aria-expanded"), "false");
  click(b);
  const id = b.getAttribute("aria-controls")!;
  const pop = document.getElementById(id);
  assert.equal(pop?.textContent, "The long version.");
  assert.equal(b.getAttribute("aria-expanded"), "true");
  act(() => void document.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  assert.equal(document.getElementById(id), null);
  click(b);
  act(() => void document.body.dispatchEvent(new dom.window.MouseEvent("pointerdown", { bubbles: true })));
  assert.equal(b.getAttribute("aria-expanded"), "false");
});

test("the popover is drawn on the body, above the cards, and a tap on it keeps it open", () => {
  const host = render();
  const b = host.querySelector("button")!;
  click(b);
  const pop = document.getElementById(b.getAttribute("aria-controls")!)!;
  assert.equal(pop.parentElement, document.body, "not inside the card, so a later card can't cover it");
  assert.equal(host.contains(pop), false);
  assert.match(pop.className, /\bfixed\b/);
  act(() => void pop.dispatchEvent(new dom.window.MouseEvent("pointerdown", { bubbles: true })));
  assert.equal(b.getAttribute("aria-expanded"), "true");
  click(b);
});

test("the popover closes when focus leaves it", () => {
  const host = render();
  const b = host.querySelector("button")!;
  click(b);
  act(() => void b.dispatchEvent(new dom.window.FocusEvent("focusout", { bubbles: true, relatedTarget: host.querySelector("input") })));
  assert.equal(b.getAttribute("aria-expanded"), "false");
});

test("a press on the popover's text keeps it open; focus leaving the popover closes it", () => {
  const host = render();
  const b = host.querySelector("button")!;
  click(b);
  const pop = document.getElementById(b.getAttribute("aria-controls")!)!;
  // A press on the text moves focus from the (?) to the popover.
  act(() => void b.dispatchEvent(new dom.window.FocusEvent("focusout", { bubbles: true, relatedTarget: pop })));
  assert.equal(b.getAttribute("aria-expanded"), "true");
  act(() => void pop.dispatchEvent(new dom.window.FocusEvent("focusout", { bubbles: true, relatedTarget: host.querySelector("input") })));
  assert.equal(b.getAttribute("aria-expanded"), "false");
});

test("while open, the (?) is described by its popover", () => {
  const host = render();
  const b = host.querySelector("button")!;
  assert.equal(b.getAttribute("aria-describedby"), null);
  click(b);
  const id = b.getAttribute("aria-describedby");
  assert.equal(document.getElementById(id!)?.textContent, "The long version.");
  click(b);
  assert.equal(b.getAttribute("aria-describedby"), null);
});

test("the popover closes once its (?) scrolls off screen, and stays while the (?) is on screen", () => {
  const host = render();
  const b = host.querySelector("button")!;
  const at = (top: number) => (b.getBoundingClientRect = () => ({ top, bottom: top + 20, left: 100, right: 120, width: 20, height: 20, x: 100, y: top, toJSON() {} }) as DOMRect);
  at(300);
  click(b);
  const scroll = () => act(() => void document.dispatchEvent(new dom.window.Event("scroll")));
  at(-10);
  scroll();
  assert.equal(b.getAttribute("aria-expanded"), "true", "partly on screen: still open");
  at(-30);
  scroll();
  assert.equal(b.getAttribute("aria-expanded"), "false", "above the top: closed");
  at(300);
  click(b);
  at(window.innerHeight + 5);
  scroll();
  assert.equal(b.getAttribute("aria-expanded"), "false", "below the bottom: closed");
});

test("On this page highlights the last card passed, the last one at the bottom, or the one just clicked", () => {
  const ids = ["general", "backups", "push", "claude"];
  const tops = { general: -900, backups: -300, push: 400, claude: 900 };
  assert.equal(cardInView(ids, tops, 96, false, null), "backups");
  assert.equal(cardInView(ids, { ...tops, push: 40 }, 96, false, null), "push");
  assert.equal(cardInView(ids, tops, 96, true, null), "claude", "at the bottom, the last card");
  assert.equal(cardInView(ids, tops, 96, true, "push"), "push", "at the bottom, the card clicked");
  assert.equal(cardInView(ids, { backups: 500 }, 96, false, null), "general", "cards not on the page yet are skipped, and none passed leaves the first");
});

test("at the bottom: a click stays, scrolling by hand picks the last card, and a #hash card shows", () => {
  const ids = ["voice", "claude-login", "mac-access"];
  const tops = { voice: -400, "claude-login": 300, "mac-access": 560 }; // none of the last cards reaches the top
  // Clicked "Claude login" then "Mac access" with the page already at the bottom: nothing scrolls, the click's pin shows.
  const clicked = { id: "mac-access", top: 4465 };
  assert.equal(cardInView(ids, tops, 96, true, keepPin(clicked, 4465)?.id ?? null), "mac-access");
  // Scrolling by hand moves the scroller: the click's pin goes, and the bottom picks the last card.
  assert.equal(keepPin({ id: "voice", top: 4000 }, 4465), null);
  assert.equal(cardInView(ids, tops, 96, true, keepPin({ id: "voice", top: 4000 }, 4465)?.id ?? null), "mac-access");
  // Loading /settings#claude-login: the pin has no position, so the page growing doesn't drop it.
  const hash = { id: "claude-login", top: null };
  assert.deepEqual(keepPin(hash, 4431), hash);
  assert.equal(cardInView(ids, tops, 96, true, keepPin(hash, 4465)?.id ?? null), "claude-login");
});

test("the side nav lists every card in page order: Preferences after General in place of the one-toggle cards, Hand-offs in an org", () => {
  const ids = (offers: object, org: boolean) => settingsSections(offers, org).map(([id]) => id);
  assert.deepEqual(ids({}, false), ["general", "preferences", "backups", "workspaces", "github", "spend", "shortcuts", "push", "https", "claude-login"]);
  assert.deepEqual(ids({ herdr: true, voice: true, mac_access: true }, true), ["general", "preferences", "backups", "handoffs", "workspaces", "github", "spend", "shortcuts", "herdr", "push", "https", "voice", "claude-login", "mac-access"]);
});

test("Toggle: the label and the hint both toggle the switch, and the (?) sits outside the label", async () => {
  const { Toggle } = await vite.ssrLoadModule("/src/components/Toggle.tsx");
  const host = document.body.appendChild(document.createElement("div"));
  const seen: boolean[] = [];
  const draw = (disabled = false) => act(() => createRoot(host).render(createElement(Toggle, { on: false, onChange: (v: boolean) => seen.push(v), label: "Quiet hours", hint: "No wake-ups at night.", help: "The long version.", disabled })));
  draw();
  const sw = host.querySelector("[role=switch]") as HTMLButtonElement;
  const [label, hint] = [...host.querySelectorAll("label")];
  assert.equal(label.htmlFor, sw.id);
  assert.equal(hint.htmlFor, sw.id);
  assert.equal(sw.getAttribute("aria-labelledby"), label.id, "the switch is named by the label alone");
  assert.equal(sw.getAttribute("aria-describedby"), hint.id);
  click(label);
  click(hint);
  assert.deepEqual(seen, [true, true]);
  assert.equal(host.querySelector("label button"), null);
  assert.equal(host.querySelector("button[aria-label='More about Quiet hours']")?.closest("label"), null);
});

test("Toggle: disabled while its value loads, a click does nothing", async () => {
  const { Toggle } = await vite.ssrLoadModule("/src/components/Toggle.tsx");
  const host = document.body.appendChild(document.createElement("div"));
  const seen: boolean[] = [];
  act(() => createRoot(host).render(createElement(Toggle, { on: false, onChange: (v: boolean) => seen.push(v), label: "Lead", disabled: true })));
  const sw = host.querySelector("[role=switch]") as HTMLButtonElement;
  assert.equal(sw.disabled, true);
  click(sw);
  click(host.querySelector("label")!);
  assert.deepEqual(seen, []);
});
