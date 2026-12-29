# A Helper Mac runs Loft in helper mode and connects to the one Loft in charge

Status: accepted (2026-12-29)

## Context
Agents start heavy commands (renders, game tests) straight from their own shell, and nothing limits how many run at once, so several teams can fill one Mac while the user's other Mac sits idle. A second Loft on that Mac doesn't help: it would have its own agents, memory and chat, and because a spec's Owner is a GitHub login (ADR 0008), two Lofts of the same user both count as the Owner and could deliver the same spec twice.

Loft listens only on this machine's loopback address and has no token (ADR 0004). Other devices reach it through Tailscale. The Mac app is sandboxed, so it can't run arbitrary programs.

## Decision
- **One Loft is in charge.** It keeps the agents, chat, memory, tickets and the queue of heavy jobs. A Helper Mac only runs the heavy jobs it is given; jobs never go the other way.
- **The Helper Mac runs the same Loft program in a helper mode**, in the background, as the user. The Loft in charge supplies the program and keeps it on its own version.
- **The Helper Mac connects to the Loft in charge, over Tailscale only.** It opens no port of its own. The user approves it once, by comparing a short code, and each Helper Mac has its own key, which stops working as soon as the Helper Mac is removed.
- **A heavy job has the user's full access on the Helper Mac**, as an agent's commands have on the main Mac, and follows the agent's same permission rules. Agents may install the programs their jobs need there. An agent on Codex doesn't use it: its heavy jobs stay on the main Mac.
- **The files on the main Mac are the originals.** An agent has a workspace on the Helper Mac with copies of the folders its jobs named, and results come back only when a job ends.

Rejected:
- **SSH**, built into macOS. It needs no program of ours, but the main Mac would have to reach into the other one, and following a job through a dropped connection, keeping the Mac awake and cleaning up would all be scripts run from far away.
- **A separate app**: its own releases and signing, and a version that can differ from Loft's.
- **Two equal Lofts sending each other jobs**: two chats and memories to follow, and the double Delivery above.
- **Limiting a job to its own folder**: tried, and a small render worked, but the user wants the Helper Mac to be shared the way the main Mac is.
- **A live shared folder**: slow for renders, and it stops with the connection.

## Consequences
- A mistake in a heavy job can change or delete the user's own files on the Helper Mac.
- Whoever controls the Loft in charge can run commands on every Helper Mac. An agent's `curl` can approve a Helper Mac or change its settings, like any other write (ADR 0004).
- The link has the first key that Loft itself checks on its API. It covers only what a Helper Mac calls; the rest of the API stays as ADR 0004 describes.
- A job whose Helper Mac is gone for too long starts again from the beginning on another Mac, so a heavy job must be safe to run twice.
- A Helper Mac must be a Mac with the same kind of processor as the main one, since the main Mac builds the program for its own kind.
- Loft CI stays on the main Mac for now.
