import { test } from "node:test";
import assert from "node:assert/strict";
import { agentFile, agentFileName, importPayload, MAX_AGENT_FILE, parseAgentFile, uniqueName } from "../src/lib/agentFile.ts";
import type { Agent } from "../src/lib/api.ts";

const agent = {
  id: "a1",
  name: "Loft Dev",
  group: "loft",
  project: "loft",
  projects: ["loft", "loft-workers"],
  role: "dev",
  prompt: "Build features for loft.",
  personality: "Direct.",
  model: "opus",
  interval_minutes: 60,
  quiet_hours: [{ days: [5, 6], start: "00:00", end: "23:59" }],
  avatar: { svg: "<svg xmlns=\"http://www.w3.org/2000/svg\"/>" },
  allowed_tools: ["Bash"],
  disallowed_tools: [],
  mcp_servers: { github: { env: { TOKEN: "secret" } } },
  permission_mode: "auto",
  session_id: "s1",
  memory_index: "memories",
  status_text: "Working on #978",
  total_cost_usd: 12,
  created_by: "lead",
} as unknown as Agent;

test("the export holds the agent's definition and none of what is private", () => {
  const f = agentFile(agent);
  assert.deepEqual(Object.keys(f).sort(), ["avatar", "interval_minutes", "loft_agent", "model", "name", "personality", "prompt", "quiet_hours", "role"]);
  assert.equal(f.loft_agent, 1);
  const text = JSON.stringify(f);
  for (const leak of ["a1", "loft-workers", "secret", "Bash", "s1", "memories", "Working on", "lead\"", "\"group\"", "\"projects\""]) {
    assert.ok(!text.includes(leak), `${leak} leaked: ${text}`);
  }
});

test("the file is named after the agent, with nothing a path could use", () => {
  assert.equal(agentFileName("Loft Dev"), "Loft Dev.loft-agent.json");
  assert.equal(agentFileName("../../etc/x"), "....etcx.loft-agent.json");
  assert.equal(agentFileName("///"), "agent.loft-agent.json");
});

test("export then import gives the same instructions, role, model, schedule and sticker", () => {
  const text = JSON.stringify(agentFile(agent), null, 2);
  const parsed = parseAgentFile(text, text.length);
  assert.ok("file" in parsed);
  const { payload, note } = importPayload(parsed.file, "acme", ["web"], []);
  assert.equal(note, "");
  assert.deepEqual(payload, {
    name: "Loft Dev", group: "acme", projects: ["web"], role: "dev", prompt: agent.prompt, personality: agent.personality,
    model: "opus", interval_minutes: 60, quiet_hours: agent.quiet_hours, avatar: agent.avatar,
  });
});

test("only known fields come through from a file", () => {
  const text = JSON.stringify({ ...agentFile(agent), mcp_servers: { x: {} }, permission_mode: "bypassPermissions", allowed_tools: ["*"] });
  const parsed = parseAgentFile(text, text.length);
  assert.ok("file" in parsed);
  const { payload } = importPayload(parsed.file, "", [], []);
  assert.ok(!("mcp_servers" in payload) && !("permission_mode" in payload) && !("allowed_tools" in payload));
});

test("a name already taken gets the first free suffix", () => {
  assert.equal(uniqueName("Loft Dev", ["Moss"]), "Loft Dev");
  assert.equal(uniqueName("Loft Dev", ["loft dev"]), "Loft Dev (2)");
  assert.equal(uniqueName("Loft Dev", ["Loft Dev", "Loft Dev (2)"]), "Loft Dev (3)");
  const parsed = parseAgentFile(JSON.stringify(agentFile(agent)), 10);
  assert.ok("file" in parsed);
  assert.equal(importPayload(parsed.file, "", [], [{ name: "Loft Dev", group: "", role: "dev" }]).payload.name, "Loft Dev (2)");
});

test("a Lead comes in as Custom when its group has a Lead or it has no group, so no other agent changes", () => {
  const lead = { ...agentFile(agent), role: "lead" };
  const others = [{ name: "Boss", group: "loft", role: "lead" }];
  assert.equal(importPayload(lead, "acme", [], others).payload.role, "lead");
  const clash = importPayload(lead, "loft", [], others);
  assert.equal(clash.payload.role, "custom");
  assert.equal(clash.note, "loft already has a Lead: it comes in as Custom.");
  const none = importPayload(lead, " ", [], []);
  assert.equal(none.payload.role, "custom");
  assert.match(none.note, /Only an agent with a group can be Lead/);
});

test("invalid, oversized and newer files are refused with a plain message", () => {
  const ok = agentFile(agent);
  const refused = (text: string, size = text.length) => {
    const r = parseAgentFile(text, size);
    assert.ok("error" in r, text);
    return r.error;
  };
  assert.equal(refused("not json"), "This isn't a Loft agent file.");
  assert.equal(refused("[]"), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ name: "x" })), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ ...ok, loft_agent: "1" })), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ ...ok, name: "  " })), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ ...ok, prompt: 3 })), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ ...ok, interval_minutes: -5 })), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ ...ok, avatar: "<svg/>" })), "This isn't a Loft agent file.");
  assert.equal(refused(JSON.stringify({ ...ok, loft_agent: 2 })), "This agent file comes from a newer Loft: update Loft to import it.");
  assert.equal(refused(JSON.stringify(ok), MAX_AGENT_FILE + 1), "This file is too big for an agent file (over 256 KB).");
});
