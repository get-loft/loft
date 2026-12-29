#!/usr/bin/env python3
"""The test Loft's Claude (scripts/test-loft.sh, docs/test-loft.md): Loft runs it as `claude` for every agent run. It
reads the first message Loft sends (stream-json on stdin), answers it in Claude Code's stream-json, and exits.
No model runs and nothing leaves the machine; its tool calls go to the test Loft's own MCP server.

    fake_claude.py --kit <test loft folder> <the arguments Loft passes claude>

In <test loft folder>/claude it keeps:
  prompts/<n>.txt  every prompt it got, whole, its agent's name on the first line.
  calls.log        one JSON line per run ({"at", "agent", "cwd", "prompt"}: the prompt's first 200 characters).
  replies.json     optional: [{"when": "regex", "reply": "text", "tools": [{"name": "heartbeat_ok",
                   "arguments": {...}}], "sleep": 0}]. The first rule whose "when" matches the prompt
                   answers it: it waits "sleep" seconds, calls each of "tools" on Loft's MCP server
                   (the name without mcp__loft__), then says "reply" ({prompt} is the prompt's first
                   80 characters). Without a match: the built-in rules below.
  models.json      optional: the models it says it has when Loft asks (as Claude Code lists them), instead of MODELS.

Standard library only.
"""

import json
import os
import re
import sys
import time
import urllib.request

BUILT_IN = [
    {"when": r"[Hh]eartbeat|scheduled wake|\[Loft: wake", "reply": "HEARTBEAT_OK",
     "tools": [{"name": "heartbeat_ok", "arguments": {"note": "Nothing to do (fake Claude)"}}]},
    {"when": "", "reply": "Fake reply to: {prompt}"},
]

EFFORTS = ["low", "medium", "high", "xhigh", "max"]


def model(value, name, description, resolved=None, efforts=EFFORTS):
    m = {"value": value, "resolvedModel": resolved or value, "displayName": name, "description": description}
    # Claude Code says nothing of the efforts of a model that takes none.
    return dict(m, supportsEffort=True, supportedEffortLevels=efforts) if efforts else m


# Made up, but shaped like Claude Code's: the aliases with their version, then older versions by their full names, some
# with fewer efforts or none.
MODELS = [
    model("default", "Default (recommended)", "Opus 5.6 · For complex work and everyday tasks", "claude-opus-5-6"),
    model("opus", "Opus 5.6", "For complex work and everyday tasks", "claude-opus-5-6"),
    model("fable", "Fable 5.2", "For your toughest challenges", "claude-fable-5-2"),
    model("sonnet", "Sonnet 5.6", "Most efficient for simpler tasks", "claude-sonnet-5-6"),
    model("haiku", "Haiku 5.5", "Fastest for quick answers", "claude-haiku-5-5"),
    model("claude-opus-5-5", "Opus 5.5", "For complex work and everyday tasks"),
    model("claude-haiku-4-5", "Haiku 4.5", "Fastest for quick answers", efforts=None),
    model("claude-sonnet-5", "Sonnet 5", "Most efficient for simpler tasks"),
    model("claude-opus-4-6", "Opus 4.6", "For complex work and everyday tasks", efforts=["low", "medium", "high", "max"]),
]


def out(line):
    sys.stdout.write(json.dumps(line) + "\n")
    sys.stdout.flush()


def arg(args, name):
    return args[args.index(name) + 1] if name in args and args.index(name) + 1 < len(args) else None


def prompt_of(line):
    try:
        content = json.loads(line)["message"]["content"]
    except (ValueError, KeyError, TypeError):
        return line.strip()
    if isinstance(content, list):
        return "".join(c.get("text", "") for c in content if isinstance(c, dict))
    return str(content)


def answer_control(line, dir):
    """Answers Loft's question about the models (harness.rs), which is no prompt; False when `line` is one."""
    try:
        request = json.loads(line)
        if request["type"] != "control_request":
            return False
    except (ValueError, KeyError, TypeError):
        return False
    models = MODELS
    try:
        with open(os.path.join(dir, "models.json")) as f:
            models = json.load(f)
    except (OSError, ValueError):
        pass
    out({"type": "control_response", "response": {"subtype": "success", "request_id": request.get("request_id"), "response": {"models": models}}})
    return True


def call_tool(mcp, name, arguments):
    """Calls `name` on Loft's MCP server (the one --mcp-config names), and returns its text."""
    if not mcp:
        return "no MCP server"
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}}).encode()
    headers = dict({"content-type": "application/json", "accept": "application/json, text/event-stream"}, **mcp.get("headers", {}))
    try:
        with urllib.request.urlopen(urllib.request.Request(mcp["url"], data=body, headers=headers), timeout=60) as r:
            text = r.read().decode("utf-8", "replace")
    except Exception as e:
        return "MCP call failed: %s" % e
    # A JSON reply, or server-sent events whose data lines hold it.
    data = [l[5:].strip() for l in text.splitlines() if l.startswith("data:")] or [text]
    for d in data:
        try:
            result = json.loads(d).get("result") or {}
            return "\n".join(c.get("text", "") for c in result.get("content", [])) or d
        except (ValueError, AttributeError):
            continue
    return text


def main():
    args = sys.argv[1:]
    kit = arg(args, "--kit") or "."
    dir = os.path.join(kit, "claude")
    os.makedirs(os.path.join(dir, "prompts"), exist_ok=True)
    line = sys.stdin.readline()
    if answer_control(line, dir):
        return
    prompt = prompt_of(line)
    agent = arg(args, "--name") or ""
    n = "%d-%d" % (time.time() * 1000, os.getpid())
    with open(os.path.join(dir, "prompts", n + ".txt"), "w") as f:
        f.write(agent + "\n" + prompt)
    with open(os.path.join(dir, "calls.log"), "a") as f:
        f.write(json.dumps({"at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "agent": agent, "cwd": os.getcwd(), "prompt": prompt[:200]}) + "\n")

    mcp = None
    config = arg(args, "--mcp-config")
    if config:
        try:
            text = open(config).read() if os.path.exists(config) else config
            mcp = json.loads(text).get("mcpServers", {}).get("loft")
        except (ValueError, OSError):
            mcp = None

    rules = []
    try:
        with open(os.path.join(dir, "replies.json")) as f:
            rules = json.load(f)
    except (OSError, ValueError):
        pass
    rule = next(r for r in rules + BUILT_IN if re.search(r.get("when", ""), prompt))

    session = "fake-" + n
    out({"type": "system", "subtype": "init", "session_id": session, "cwd": os.getcwd(), "tools": [], "mcp_servers": [],
         "model": "fake", "slash_commands": [], "skills": []})
    time.sleep(rule.get("sleep", 0))
    for i, t in enumerate(rule.get("tools", [])):
        id = "toolu_%s_%d" % (n.replace("-", ""), i)
        out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "mcp__loft__" + t["name"], "input": t.get("arguments", {})}]}, "session_id": session})
        out({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": call_tool(mcp, t["name"], t.get("arguments", {}))}]}, "session_id": session})
    short = re.sub(r"\s+", " ", prompt)[:80]
    reply = rule.get("reply", "").replace("{prompt}", short)
    out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "text", "text": reply}]}, "session_id": session})
    out({"type": "result", "subtype": "success", "is_error": False, "result": reply, "num_turns": 1, "session_id": session,
         "total_cost_usd": 0, "usage": {"input_tokens": 0, "output_tokens": 0}})


if __name__ == "__main__":
    main()
