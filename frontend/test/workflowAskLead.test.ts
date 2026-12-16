// The workflow check's offer to ask the Lead for the PR that has the heavy jobs skip the draft (#712), in jsdom with
// `api.send` stubbed: on the end-of-planning card and on the Delivery line, the button sends the Lead the server's
// message, then links to its chat; a failed send says why and keeps the button. With Loft CI marking the Delivery's
// commits (#782), a note that the draft spends no minutes instead.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { close() {} } });

let vite: ViteDevServer;
let MemoryRouter: (p: object) => ReactNode;
let WorkflowWarnings: (p: object) => ReactNode;
let WorkflowLine: (p: object) => ReactNode;
let api: Record<string, unknown>;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
  ({ WorkflowWarnings, WorkflowLine } = await vite.ssrLoadModule("/src/components/WorkflowWarnings.tsx"));
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
});
after(() => vite.close());

const MESSAGE = "Open a PR on Kiln/Shop that has the heavy jobs of .github/workflows/ci.yml skip the draft PR. I'll merge it.";
const check = (askLead: object | null | undefined) => ({
  warnings: [{ kind: "heavy_in_draft", workflow: ".github/workflows/ci.yml", text: "`test` runs on the draft spec PR." }],
  minutes_per_ticket: 12,
  measured: true,
  text: "Each ticket will spend about 12 minutes.",
  checked_at: "2026-12-15T10:00:00Z",
  ...(askLead === undefined ? {} : { ask_lead: askLead }),
});
const LENA = { agent_id: "a-lena", agent_name: "Lena", message: MESSAGE };

async function render(node: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(h(MemoryRouter, null, node)));
  return div;
}
const button = (div: HTMLElement) => div.querySelector<HTMLButtonElement>("[data-ask-lead-workflows]");

for (const [where, View] of [["the end-of-planning card", () => WorkflowWarnings], ["the Delivery line", () => WorkflowLine]] as const) {
  test(`on ${where}, Ask <Lead> sends the Lead the server's message, then links to its chat`, async () => {
    const sent: unknown[] = [];
    api.send = (id: string, text: string) => (sent.push([id, text]), Promise.resolve({}));
    const div = await render(h(View(), { check: check(LENA) }));
    const b = button(div)!;
    assert.match(b.textContent!, /Ask Lena for the PR/);
    await act(async () => b.click());
    assert.deepEqual(sent, [["a-lena", MESSAGE]]);
    assert.equal(button(div), null);
    const link = [...div.querySelectorAll("a")].find((a) => /Sent to Lena · open its chat/.test(a.textContent!))!;
    assert.equal(link.getAttribute("href"), "/agents/a-lena");
  });

  test(`on ${where}, a send that fails says why and keeps the button`, async () => {
    api.send = () => Promise.reject(new Error("Lena is busy"));
    const div = await render(h(View(), { check: check(LENA) }));
    await act(async () => button(div)!.click());
    assert.match(div.textContent!, /Lena is busy/);
    assert.ok(button(div), "still offered");
    assert.doesNotMatch(div.textContent!, /Sent to Lena/);
  });

  test(`on ${where}, with the commits marked it says the draft spends no minutes, with no warning or offer`, async () => {
    const text = "Every commit the Delivery pushes ends with `skip-checks: true`, so GitHub runs no workflow on the draft. The workflows run once, on the ready PR (about 7 min).";
    const div = await render(h(View(), { check: { ...check(undefined), marks: true, text } }));
    assert.ok(div.querySelector("[data-workflows-marked]"));
    assert.equal(button(div), null);
    assert.equal(div.querySelector("[role=alert]"), null, "not a warning");
    assert.doesNotMatch(div.textContent!, /spend more Actions minutes|use extra Actions minutes|runs on the draft spec PR/);
    assert.match(div.textContent!, /Every commit the Delivery pushes ends with skip-checks: true, so GitHub runs no workflow on the draft/);
    assert.equal(div.querySelector("code")!.textContent, "skip-checks: true");
    // The same with Loft CI and At the end: nothing says Loft CI checked the draft (#802).
    assert.doesNotMatch(div.textContent!, /Loft CI/);
  });

  test(`on ${where}, the offer says the heavy jobs run once on the ready PR, without saying Loft CI checks each ticket (#804)`, async () => {
    api.send = () => Promise.resolve({});
    const div = await render(h(View(), { check: check(LENA) }));
    assert.match(div.textContent!, /The heavy jobs can skip the draft and run once, on the ready PR; each ticket still waits for the rest\. You merge the PR\./);
    assert.doesNotMatch(div.textContent!, /Loft CI/);
  });

  test(`on ${where}, there's no offer without a Lead to ask or without heavy jobs on the draft`, async () => {
    for (const ask of [null, undefined]) {
      const div = await render(h(View(), { check: check(ask) }));
      assert.equal(button(div), null);
      assert.match(div.textContent!, /Loft changes no workflow/);
    }
  });
}

test("the end-of-planning card's warning says each ticket waits for GitHub's CI, so every push runs the workflows", async () => {
  const div = await render(h(WorkflowWarnings, { check: check(LENA) }));
  assert.match(div.textContent!, /Each ticket waits for GitHub's CI, so every push runs them\. Loft changes no workflow, and the Delivery runs either way\./);
});
