# Agents may draw their own HTML, only in a sealed frame

Status: accepted (2026-12-09)

## Context
Agents place Components in their replies with the `show` tool. Most Components come from a fixed library that Loft draws with its own code, following DESIGN.md (ADR 0007). The user also wants agents to send their own HTML, styles and scripts for what the library can't draw. HTML in the chat page could read the page and call Loft's API as the user (approve a permission, for example), and it may come from text the agent copied off the web. It also can't follow DESIGN.md by construction.

## Decision
An agent's own HTML is one Component among the others. It is drawn only in a sandboxed frame with no same-origin access: it can run its own scripts and styles and load from the web, but it can't read Loft's page, its cookies or its storage, or call Loft's API. The frame gets Loft's design tokens as CSS variables, so the agent can match Loft's look, but nothing enforces them. Its height fits its content up to about one screen, with Open full for anything taller.

Rejected: a fixed library only (the user wants room beyond it), and HTML inserted into the page itself (unsafe).

## Consequences
- Agents can show anything a web page can, without waiting for a new Component.
- HTML Components are exempt from DESIGN.md's rules; every fixed Component still follows them.
- The frame's sandbox is a security boundary: loosening it (same-origin, top navigation) needs a new decision.
- The iPhone and Mac show the text version of an HTML Component until they get their own drawing.
