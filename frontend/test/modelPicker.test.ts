// The chat's model button and its panel in jsdom, and the agent's settings, with the server stubbed (#1332).
import { after, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, localStorage: dom.window.localStorage, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Element", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
let stream: { onmessage?: (m: { data: string }) => void; onopen?: () => void };
Object.assign(globalThis, { EventSource: class { constructor() { stream = this as any; } addEventListener() {} removeEventListener() {} close() {} } });

const EFFORTS = ["low", "medium", "high", "xhigh", "max"];
const claude = (opus: string) => ({
  id: "claude", label: "Claude Code", installed: true, names: { "claude-opus-9-1": "Opus 9.1" },
  models: [
    { id: "sonnet", label: "Sonnet 9.2", description: "For simpler tasks", efforts: EFFORTS },
    { id: "opus", label: opus, description: "For complex work", efforts: EFFORTS },
  ],
});
/** Claude Code with older versions: one with fewer efforts, one with none. */
const withOlder = (opus = "Opus 9.2") => ({
  ...claude(opus),
  names: { "claude-opus-9-2": opus, "claude-sonnet-8": "Sonnet 8", "claude-opus-9-1": "Opus 9.1", "claude-haiku-8": "Haiku 8" },
  older: [
    { id: "claude-sonnet-8", label: "Sonnet 8", description: "For simpler tasks", efforts: EFFORTS },
    { id: "claude-opus-9-1", label: "Opus 9.1", description: "For complex work", efforts: ["low", "medium", "max"] },
    { id: "claude-haiku-8", label: "Haiku 8", description: "Fast", efforts: [] },
  ],
});
const codex = (installed: boolean) => ({
  id: "codex", label: "Codex", installed, names: {},
  models: [{ id: "gpt-a", label: "GPT A", description: "", efforts: ["low", "high"] }, { id: "gpt-b", label: "GPT B", description: "", efforts: [] }],
});
let org: object = { on: false };
let harnesses: object[] = [];
let saved: object[] = [];
let refuse = false;
const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json" } });
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "PATCH") {
    saved.push(JSON.parse(String(init.body)));
    return refuse ? json({ error: "No such model" }, 400) : json({});
  }
  return json(url.endsWith("/harnesses") ? harnesses : url.includes("/org") ? org : []);
}) as typeof fetch;

let vite: ViteDevServer;
let mods: Record<string, any>;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  mods = Object.assign({}, ...await Promise.all(["/src/pages/agents/ModelPicker.tsx", "/src/pages/agents/Inspector.tsx", "/src/components/Shortcuts.tsx", "/src/lib/org.ts", "/test/withRouter.ts"].map((p) => vite.ssrLoadModule(p))));
});
after(() => vite.close());

const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r)); });
let unmount = () => {};
beforeEach(() => {
  unmount();
  saved = [];
  refuse = false;
});

async function mount(node: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(mods.MemoryRouter, null, node)));
  unmount = () => {
    act(() => root.unmount());
    div.remove();
  };
  await settle();
  // The list is shared by every test: what this one's server has comes as the event it sends.
  act(() => stream.onmessage?.({ data: JSON.stringify({ type: "harnesses", harnesses }) }));
  return div;
}
const agent = { id: "a1", name: "Moss", model: "opus", effort: "high", avatar: { svg: "<svg/>" }, group: "", projects: [], permission_mode: "auto", personality: "", prompt: "" };
/** The chat's bottom: a chat box, the model button and the app's shortcuts. */
async function chat(over: object = {}) {
  const errors: (string | null)[] = [];
  const div = await mount([
    h("textarea", { key: "t", "data-chat-input": true, defaultValue: "my draft" }),
    h(mods.ModelPicker, { key: "m", agent: { ...agent, ...over }, onError: (e: string | null) => errors.push(e) }),
    h(mods.Shortcuts, { key: "s" }),
  ]);
  const button = div.querySelector<HTMLButtonElement>("[data-model-button]")!;
  return { div, button, errors, box: div.querySelector("textarea")!, menu: () => div.querySelector('[role="menu"]') };
}
const press = (key: string, o: object = {}) => {
  const e = new dom.window.KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...o });
  act(() => void document.activeElement!.dispatchEvent(e));
  // jsdom doesn't click a button on Enter.
  if (key === "Enter" && !e.defaultPrevented) act(() => (document.activeElement as HTMLElement).click());
  return e;
};
const altM = () => press("µ", { code: "KeyM", altKey: true });
/** The open dialog, asking before a new harness. */
const dialog = () => document.querySelector('[role="dialog"]');
const answer = (label: string) => act(() => [...dialog()!.querySelectorAll("button")].find((b) => b.textContent === label)!.click());
const focused = () => document.activeElement!.textContent;
const checked = (m: Element) => [...m.querySelectorAll('[aria-checked="true"]')].map((b) => b.querySelector(".block")?.textContent ?? b.textContent);

test("the button reads the version and the effort, and follows an updated Claude Code", async () => {
  harnesses = [claude("Opus 9.2"), codex(true)];
  const { button } = await chat();
  assert.equal(button.textContent, "Opus 9.2·High");
  assert.equal(button.getAttribute("aria-label"), "Model: Opus 9.2, High effort, Claude Code");
  act(() => stream.onmessage?.({ data: JSON.stringify({ type: "harnesses", harnesses: [claude("Opus 9.3"), codex(true)] }) }));
  assert.match(button.textContent!, /^Opus 9\.3/, "with no reload");
});

test("a full model name reads as Claude Code names it, or raw when it doesn't know it", async () => {
  harnesses = [claude("Opus 9.2")];
  assert.match((await chat({ model: "claude-opus-9-1", effort: "" })).button.textContent!, /^Opus 9\.1$/);
  unmount();
  const { button, menu } = await chat({ model: "claude-mystery-1", effort: "" });
  assert.equal(button.textContent, "claude-mystery-1");
  act(() => button.click());
  assert.deepEqual(checked(menu()!), ["Claude Code", "claude-mystery-1", "Default"], "it's in the panel, picked");
  assert.deepEqual(saved, [], "nothing changed it");
});

test("⌥M opens it from the chat box; the arrows move, Enter picks, Escape goes back to the draft", async () => {
  harnesses = [claude("Opus 9.2"), codex(true)];
  const { box, menu } = await chat();
  box.focus();
  assert.ok(altM().defaultPrevented, "it types nothing");
  assert.match(focused()!, /^Opus 9\.2/, "starts on the current model");
  assert.deepEqual(checked(menu()!), ["Claude Code", "Opus 9.2", "High"]);
  press("ArrowUp");
  assert.match(focused()!, /^Sonnet 9\.2/);
  press("Enter");
  press("ArrowDown");
  press("ArrowDown");
  assert.equal(focused(), "High", "the effort row starts on the current one");
  press("ArrowRight");
  assert.equal(focused(), "Extra high");
  press("Enter");
  assert.deepEqual(checked(menu()!), ["Claude Code", "Sonnet 9.2", "Extra high"], "shown at once");
  press("ArrowDown");
  assert.equal(focused(), "Claude Code", "round to the first row");
  await settle();
  assert.deepEqual(saved, [{ model: "sonnet" }, { effort: "xhigh" }], "in the order they were picked");
  press("Escape");
  assert.equal(menu(), null);
  assert.equal(document.activeElement, box);
  assert.equal(box.value, "my draft");
});

test("⌥M again closes it, and a held key doesn't flicker", async () => {
  harnesses = [claude("Opus 9.2")];
  const { box, menu } = await chat();
  box.focus();
  altM();
  press("µ", { code: "KeyM", altKey: true, repeat: true });
  assert.ok(menu());
  altM();
  assert.equal(menu(), null);
  assert.equal(document.activeElement, box);
});

// On nodes `===`, not assert.equal: a failure would print all of jsdom, for minutes.
test("a click between the choices keeps the keys working, and / closes it for the chat box", async () => {
  harnesses = [claude("Opus 9.2")];
  const { button, box, menu } = await chat();
  act(() => button.click());
  act(() => (menu() as HTMLElement).focus());
  assert.ok(document.activeElement === menu(), "the panel itself takes the focus");
  press("ArrowDown");
  assert.equal(focused(), "Claude Code");
  press("/");
  assert.ok(document.activeElement === box);
  assert.ok(!menu());
});

test("when an older binding holds the model's keys, nothing shows them as the model's and Settings says why", async (t) => {
  localStorage.setItem("loft:shortcut:next", "Alt+M");
  t.after(() => localStorage.removeItem("loft:shortcut:next"));
  const { ShortcutSettings } = await vite.ssrLoadModule("/src/pages/Settings.tsx");
  const { loadCombos, formatCombo } = await vite.ssrLoadModule("/src/lib/shortcuts.ts");
  const keys = formatCombo("Alt+M");
  const div = await mount(h(ShortcutSettings));
  const rows = [...div.querySelectorAll("kbd")].slice(0, 3).map((k) => k.textContent);
  assert.deepEqual(rows.slice(1), [keys, "None"]);
  assert.ok(div.textContent!.includes(`${keys} already does “Next agent that needs you”, so choosing the model has no keys.`));
  const sheet: { keys: string; label: string }[] = mods.shortcutRows(loadCombos(), { simulator: false, voice: false });
  assert.deepEqual(sheet.filter((r) => r.keys === keys).map((r) => r.label), ["Next agent that needs you"]);
  assert.ok(!sheet.some((r) => r.label === "Choose the model in a chat"));
  unmount();
  harnesses = [claude("Opus 9.2")];
  const { button } = await chat();
  act(() => button.focus());
  assert.ok(!document.body.textContent!.includes(keys), "not in the button's tooltip");
});

test("a harness that isn't installed says so and can't be picked; an installed one shows its models", async () => {
  harnesses = [claude("Opus 9.2"), codex(false)];
  const { button, menu } = await chat();
  act(() => button.click());
  const off = [...menu()!.querySelectorAll("button")].find((b) => b.textContent!.startsWith("Codex"))!;
  assert.equal(off.textContent, "Codex · not installed");
  assert.equal(off.getAttribute("aria-disabled"), "true");
  act(() => off.click());
  await settle();
  assert.deepEqual(saved, []);
  act(() => stream.onmessage?.({ data: JSON.stringify({ type: "harnesses", harnesses: [claude("Opus 9.2"), codex(true)] }) }));
  act(() => off.click());
  answer("Switch to Codex");
  assert.deepEqual(checked(menu()!), ["Codex", "GPT A", "High"], "its first model, with the panel open for the next pick");
  await settle();
  assert.deepEqual(saved, [{ harness: "codex" }]);
});

test("switching to Codex first says it stops asking and starts a new session; Cancel changes nothing", async () => {
  harnesses = [claude("Opus 9.2"), codex(true)];
  const { box, button, menu } = await chat();
  const pick = (label: string) => act(() => [...menu()!.querySelectorAll("button")].find((b) => b.textContent === label)!.click());
  box.focus();
  altM();
  pick("Codex");
  assert.match(dialog()!.textContent!, /On Codex, Moss never asks for permission: it runs without your approval, writes only in its workspace, and has network access\./);
  assert.match(dialog()!.textContent!, /starts a new session/);
  answer("Cancel");
  await settle();
  assert.ok(!dialog());
  assert.deepEqual(saved, []);
  assert.equal(button.textContent, "Opus 9.2·High");
  assert.ok(document.activeElement === box, "back in the draft");
  altM();
  pick("Codex");
  press("Escape");
  await settle();
  assert.ok(!dialog());
  assert.deepEqual(saved, [], "Escape cancels too");
  altM();
  pick("Codex");
  answer("Switch to Codex");
  await settle();
  assert.deepEqual(saved, [{ harness: "codex" }], "the permission mode isn't touched");
});

test("switching to Claude Code only says it starts a new session", async () => {
  harnesses = [claude("Opus 9.2"), codex(true)];
  const { button, menu } = await chat({ harness: "codex", model: "gpt-a", effort: "" });
  act(() => button.click());
  act(() => [...menu()!.querySelectorAll("button")].find((b) => b.textContent === "Claude Code")!.click());
  assert.match(dialog()!.textContent!, /starts a new session/);
  assert.doesNotMatch(dialog()!.textContent!, /permission/);
  answer("Switch to Claude Code");
  await settle();
  assert.deepEqual(saved, [{ harness: "claude" }]);
});

test("a Codex model with no effort shows no effort row", async () => {
  harnesses = [claude("Opus 9.2"), codex(true)];
  const { button, menu } = await chat({ harness: "codex", model: "gpt-b" });
  assert.equal(button.textContent, "GPT B");
  act(() => button.click());
  assert.equal(menu()!.querySelector('[aria-label="Effort"]'), null);
});

test("an agent shared by someone else shows its model and why it can't be changed", async () => {
  harnesses = [claude("Opus 9.2")];
  org = { on: true, me: "me", owner: false, members: [], auto_approve: "none", handoffs: [] };
  mods.refreshOrg();
  const { button, box, menu } = await chat({ shared_by: "ana" });
  assert.equal(button.textContent, "Opus 9.2·High");
  assert.equal(button.getAttribute("aria-disabled"), "true");
  assert.match(button.getAttribute("aria-description")!, /only whoever shared it, or an owner, changes its model/);
  act(() => button.click());
  box.focus();
  assert.ok(altM().defaultPrevented, "⌥M still types nothing");
  assert.equal(menu(), null);
  org = { on: false };
  mods.refreshOrg();
  await settle();
});

test("a refused pick goes back and closes the panel, so its error shows", async () => {
  harnesses = [claude("Opus 9.2")];
  refuse = true;
  const { button, menu, errors } = await chat();
  act(() => button.click());
  act(() => menu()!.querySelector<HTMLElement>("[data-models] button")!.click());
  assert.match(button.textContent!, /^Sonnet 9\.2/);
  await settle();
  assert.match(button.textContent!, /^Opus 9\.2/);
  assert.equal(menu(), null);
  assert.equal(errors.at(-1), "No such model");
});

test("a refused pick puts the focus back in the chat box, unless it went elsewhere meanwhile", async () => {
  harnesses = [claude("Opus 9.2")];
  refuse = true;
  const { box, button, menu } = await chat();
  box.focus();
  altM();
  press("ArrowUp");
  press("Enter");
  await settle();
  assert.ok(!menu());
  assert.ok(document.activeElement === box);
  altM();
  press("ArrowUp");
  press("Enter");
  press("Escape");
  button.focus();
  await settle();
  assert.ok(document.activeElement === button, "the panel was already closed");
});

test("the settings name the version, describe the model under the field and keep a full model name", async () => {
  harnesses = [claude("Opus 9.2")];
  const div = await mount(h(mods.Inspector, { agent: { ...agent, subagent_model: "claude-opus-9-1" }, groups: [], projects: [], perms: [], lastOfTeam: false, onCleared: () => {} }));
  const field = (name: string) => {
    const label = [...div.querySelectorAll("label")].find((l) => l.querySelector(".eyebrow")?.textContent === name)!;
    const select = label.querySelector("select")!;
    return { options: [...select.options].map((o) => o.text), shown: select.selectedOptions[0].text, text: label.textContent! };
  };
  assert.deepEqual(field("Model").options, ["Sonnet 9.2", "Opus 9.2"]);
  assert.equal(field("Model").shown, "Opus 9.2");
  assert.match(field("Model").text, /For complex work$/);
  assert.equal(field("Effort").shown, "High");
  assert.deepEqual(field("Subagent model").options, ["Default", "Sonnet 9.2", "Opus 9.2", "Opus 9.1"]);
  assert.equal(field("Subagent model").shown, "Opus 9.1");
});

test("under Subagent model there's no description, and a name Loft doesn't know is written out whole", async () => {
  harnesses = [claude("Opus 9.2")];
  const hint = async (over: object, name: string) => {
    const div = await mount(h(mods.Inspector, { agent: { ...agent, ...over }, groups: [], projects: [], perms: [], lastOfTeam: false, onCleared: () => {} }));
    const label = [...div.querySelectorAll("label")].find((l) => l.querySelector(".eyebrow")?.textContent === name)!;
    const text = label.querySelector("select")!.nextElementSibling?.textContent;
    unmount();
    return text;
  };
  const long = "claude-something-experimental-20261228";
  assert.equal(await hint({ subagent_model: "opus" }, "Subagent model"), undefined);
  assert.equal(await hint({ subagent_model: "" }, "Subagent model"), undefined);
  assert.equal(await hint({ subagent_model: long }, "Subagent model"), long);
  assert.equal(await hint({ model: long }, "Model"), long);
  assert.equal(await hint({}, "Model"), "For complex work");
});

const rows = (m: Element) => [...m.querySelectorAll("[data-models] button")].map((b) => b.querySelector(".block")?.textContent ?? b.textContent);
const toggle = (m: Element) => m.querySelector<HTMLElement>("[data-models] [aria-expanded]")!;

test("older versions open in the same panel, and picking one saves its full name", async () => {
  harnesses = [withOlder(), codex(true)];
  const { button, menu } = await chat({ effort: "" });
  act(() => button.click());
  assert.deepEqual(rows(menu()!), ["Sonnet 9.2", "Opus 9.2", "Older versions"]);
  assert.equal(toggle(menu()!).getAttribute("aria-expanded"), "false");
  act(() => toggle(menu()!).click());
  assert.equal(toggle(menu()!).getAttribute("aria-expanded"), "true");
  assert.deepEqual(rows(menu()!), ["Sonnet 9.2", "Opus 9.2", "Older versions", "Sonnet 8", "Opus 9.1", "Haiku 8"]);
  assert.match(menu()!.querySelector('[role="group"][aria-label="Older versions"]')!.textContent!, /^The agent stays on the version you pick here\. The ones above follow the newest\./);
  const pick = (name: string) => act(() => [...menu()!.querySelectorAll<HTMLElement>("[data-models] button")].find((b) => b.textContent!.startsWith(name))!.click());
  pick("Opus 9.1");
  assert.deepEqual(rows(menu()!), ["Sonnet 9.2", "Opus 9.2", "Older versions", "Sonnet 8", "Opus 9.1", "Haiku 8"], "picked where it is, not listed twice");
  assert.deepEqual(checked(menu()!), ["Claude Code", "Opus 9.1", "Default"]);
  pick("Opus 9.2");
  await settle();
  assert.deepEqual(saved, [{ model: "claude-opus-9-1" }, { model: "opus" }], "the newest by its alias");
});

test("an agent on an older version shows it picked with nothing opened, and only the efforts it takes", async () => {
  harnesses = [withOlder(), codex(true)];
  const { button, menu } = await chat({ model: "claude-opus-9-1", effort: "xhigh" });
  assert.equal(button.textContent, "Opus 9.1", "an effort it doesn't take isn't shown");
  act(() => button.click());
  assert.deepEqual(rows(menu()!), ["Sonnet 9.2", "Opus 9.2", "Opus 9.1", "Older versions"]);
  assert.match(focused()!, /^Opus 9\.1Stays on this version$/);
  assert.deepEqual([...menu()!.querySelectorAll('[aria-label="Effort"] button')].map((b) => b.textContent), ["Default", "Low", "Medium", "Max"]);
  // The newest moves on; the agent doesn't.
  act(() => stream.onmessage?.({ data: JSON.stringify({ type: "harnesses", harnesses: [withOlder("Opus 9.3"), codex(true)] }) }));
  assert.deepEqual([button.textContent, rows(menu()!)[1]], ["Opus 9.1", "Opus 9.3"]);
  // A Claude Code that stops listing it: still the agent's, with every effort as Loft can't tell.
  act(() => stream.onmessage?.({ data: JSON.stringify({ type: "harnesses", harnesses: [claude("Opus 9.3"), codex(true)] }) }));
  assert.deepEqual(rows(menu()!), ["Sonnet 9.2", "Opus 9.3", "Opus 9.1"], "and no empty Older versions");
});

test("a model the pickers don't offer says what a newer version does to it, in the panel and in the settings", async () => {
  const seen = async (model: string, hs: object[]) => {
    harnesses = hs;
    const { button, menu } = await chat({ model, effort: "" });
    act(() => button.click());
    const panel = menu()!.querySelector('[data-models] [aria-checked="true"] .block + .block')?.textContent;
    unmount();
    const div = await mount(h(mods.Inspector, { agent: { ...agent, model, effort: "" }, groups: [], projects: [], perms: [], lastOfTeam: false, onCleared: () => {} }));
    const label = [...div.querySelectorAll("label")].find((l) => l.querySelector(".eyebrow")?.textContent === "Model")!;
    const settings = label.querySelector("select ~ span")?.textContent;
    unmount();
    return [panel, settings];
  };
  const FOLLOWS = "Follows the newest version", STAYS = "Stays on this version";
  const base = withOlder();
  const named = { ...base, names: { ...base.names, "opus[1m]": "Opus 9.2 (1M context)" } };
  assert.deepEqual(await seen("opus[1m]", [named]), [FOLLOWS, `opus[1m] · ${FOLLOWS}`]);
  assert.deepEqual(await seen("opus[1m]", [base]), [FOLLOWS, `opus[1m] · ${FOLLOWS}`], "one Claude Code doesn't name");
  assert.deepEqual(await seen("claude-opus-9-1", [base]), [STAYS, `For complex work · ${STAYS}`], "listed");
  assert.deepEqual(await seen("claude-opus-4-1", [base]), [STAYS, `claude-opus-4-1 · ${STAYS}`], "not listed");
  assert.deepEqual(await seen("claude-opus-9-2[1m]", [base]), [STAYS, `claude-opus-9-2[1m] · ${STAYS}`], "a full name with a suffix");
  // As before: nothing on the default model, nor where there are no older versions.
  assert.deepEqual(await seen("", [base]), [undefined, undefined]);
  assert.deepEqual(await seen("claude-opus-9-1", [claude("Opus 9.2")]), ["claude-opus-9-1", "claude-opus-9-1"]);
});

test("a version with no effort shows no effort row", async () => {
  harnesses = [withOlder()];
  const { button, menu } = await chat({ model: "claude-haiku-8" });
  assert.equal(button.getAttribute("aria-label"), "Model: Haiku 8, Claude Code");
  act(() => button.click());
  assert.equal(menu()!.querySelector('[aria-label="Effort"]'), null);
});

test("the older versions work by keyboard alone, and start closed the next time", async () => {
  harnesses = [withOlder()];
  const { box, menu } = await chat({ effort: "" });
  box.focus();
  altM();
  press("ArrowDown");
  assert.equal(focused(), "Older versions");
  press("Enter");
  press("ArrowDown");
  press("ArrowDown");
  assert.equal(focused(), "Opus 9.1");
  press("Enter");
  assert.equal(focused(), "Opus 9.1", "the focus stays for the next pick");
  press("ArrowDown");
  press("ArrowDown");
  assert.equal(focused(), "Default", "on to the efforts");
  press("Escape");
  assert.ok(document.activeElement === box);
  await settle();
  assert.deepEqual(saved, [{ model: "claude-opus-9-1" }]);
  altM();
  assert.equal(toggle(menu()!).getAttribute("aria-expanded"), "false");
});

test("Codex has no older versions", async () => {
  harnesses = [withOlder(), codex(true)];
  const { button, menu } = await chat({ harness: "codex", model: "gpt-a", effort: "" });
  act(() => button.click());
  assert.deepEqual(rows(menu()!), ["GPT A", "GPT B"]);
});

test("the settings and New agent list the older versions in a group, and say which follow the newest", async () => {
  harnesses = [withOlder(), codex(true)];
  const div = await mount(h(mods.Inspector, { agent: { ...agent, effort: "xhigh", subagent_model: "claude-sonnet-8" }, groups: [], projects: [], perms: [], lastOfTeam: false, onCleared: () => {} }));
  const field = (at: Element, name: string) => {
    const label = [...at.querySelectorAll("label")].find((l) => l.querySelector(".eyebrow")?.textContent === name)!;
    const select = label.querySelector("select")!;
    const group = select.querySelector("optgroup");
    return {
      select,
      newest: [...select.children].filter((o) => o.tagName === "OPTION").map((o) => o.textContent),
      older: group && [group.label, ...[...group.children].map((o) => o.textContent)],
      hint: label.querySelector("select ~ span")?.textContent,
    };
  };
  const pick = (select: HTMLSelectElement, v: string) =>
    act(() => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLSelectElement.prototype, "value")!.set!.call(select, v);
      select.dispatchEvent(new dom.window.Event("change", { bubbles: true }));
    });
  const OLDER = ["Older versions", "Sonnet 8", "Opus 9.1", "Haiku 8"];
  const model = () => field(div, "Model");
  assert.deepEqual([model().newest, model().older, model().hint], [["Sonnet 9.2", "Opus 9.2"], OLDER, "For complex work · Follows the newest version"]);
  const sub = field(div, "Subagent model");
  assert.deepEqual([sub.newest, sub.older, sub.select.value, sub.hint], [["Default", "Sonnet 9.2", "Opus 9.2"], OLDER, "claude-sonnet-8", "Stays on this version"]);
  pick(sub.select, "");
  assert.equal(field(div, "Subagent model").hint, undefined, "nothing on the default");
  pick(model().select, "claude-opus-9-1");
  assert.deepEqual([model().hint, field(div, "Effort").select.value], ["For complex work · Stays on this version", ""], "an effort it doesn't take goes back to Default");
  assert.deepEqual([...field(div, "Effort").select.options].map((o) => o.text), ["Default", "Low", "Medium", "Max"]);
  unmount();

  const { NewAgentDialog } = await vite.ssrLoadModule("/src/pages/agents/NewAgentDialog.tsx");
  await mount(h(NewAgentDialog, { groups: [], projects: [], agents: [], onClose: () => {}, onCreated: () => {}, onImport: () => {} }));
  const fresh = () => field(document.body, "Model");
  assert.deepEqual([fresh().newest, fresh().older, fresh().hint], [["Sonnet 9.2", "Opus 9.2"], OLDER, "For simpler tasks · Follows the newest version"]);
  pick(fresh().select, "claude-haiku-8");
  assert.equal(fresh().hint, "Fast · Stays on this version");
});
