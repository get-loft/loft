# A Helper Mac runs Loft in helper mode and connects to the one Loft in charge

Status: accepted (2026-12-29), extended to Linux computers, Windows PCs and rented computers (2026-12-30, spec #1371)

## Context
Agents start heavy commands (renders, game tests) straight from their own shell, and nothing limits how many run at once, so several teams can fill one Mac while the user's other Mac sits idle. A second Loft on that Mac doesn't help: it would have its own agents, memory and chat, and because a spec's Owner is a GitHub login (ADR 0008), two Lofts of the same user both count as the Owner and could deliver the same spec twice.

Loft listens only on this machine's loopback address and has no token (ADR 0004). Other devices reach it through Tailscale. The Mac app is sandboxed, so it can't run arbitrary programs.

## Decision
- **One Loft is in charge.** It keeps the agents, chat, memory, tickets and the queue of heavy jobs. A Helper Mac only runs the heavy jobs it is given; jobs never go the other way.
- **The Helper Mac runs the same Loft program in a helper mode**, in the background, as the user. The Loft in charge supplies the program and keeps it on its own version.
- **The Helper Mac connects to the Loft in charge, over Tailscale only.** It opens no port of its own. The user approves it once, by comparing a short code, and each Helper Mac has its own key, which stops working as soon as the Helper Mac is removed.
- **A heavy job has the user's full access on the Helper Mac**, as an agent's commands have on the main Mac, and follows the agent's same permission rules. Agents may install the programs their jobs need there. An agent on Codex doesn't use it: its heavy jobs stay on the main Mac.
- **The files on the main Mac are the originals.** An agent has a workspace on the Helper Mac with copies of the folders its jobs named, and results come back only when a job ends.
- **A Linux computer (x86_64) can be a helper too**, in the same way: the same line, code, key, calls and jobs. It runs as a service of the user's own systemd, which lingers so it starts with the computer. A job goes there only when its agent says it may run on any computer, or names that one: programs and results differ from a Mac's.
- **A Windows PC is a Linux computer inside**: one line in PowerShell sets up a WSL Linux of Loft's own, beside any the user has, and runs the Linux script in it. Microsoft's list says where Ubuntu is, and WSL checks what it downloads. Windows' Task Scheduler starts a small script when the user logs in, which holds that Linux up (WSL stops one that nothing in Windows uses), keeps the PC awake during a job, and deletes it all once Loft removed the helper.
- **A job on a Windows PC doesn't reach Windows' files or programs.** Not mounting the drives isn't enough: root in WSL can mount them, and Windows serves them on a VSOCK port to anyone there. So the user jobs run as has no root, and all its processes are refused VSOCK sockets and WSLg's folders (the microphone, the Windows desktop). They run in its systemd or, to join, in a service with the same limits. It has no login shell and may not log in: WSL's own login would run a job's profile outside those limits, and a process outside shows the hidden folders in `/proc`. Programs that need root to install, the user installs.
- **The main Mac builds the Linux program itself**, from the exact commit it was built from, the first time a Linux computer is allowed and again when one is there and Loft has another version (`scripts/build-linux-helper.sh`). Rust compiles for Linux on a Mac; what it lacks is a C compiler for it, which is Zig's, one fixed version from its own site, used only when it has the checksum written in the script. The program is one file with no libraries to find, so it runs on any distribution, and like a Mac's it is checked against Loft's checksum before it runs.
- **Loft may rent a Linux computer for a pile of jobs**, once the user turns it on, through the provider's own command line tool (NVIDIA Brev), which the user logged in. It is for jobs that may run on any computer and found no room, and is deleted after them. The user chooses how many there may be at the same time, 1 until they do, as each costs money (#1427). Loft starts one at a time and looks at the queue again once it is ready, so a pile of jobs never rents two where one is enough. The monthly limit is for all together: before it rents one more, an hour of each must be left.
- **A rented computer reaches only what a helper calls.** It isn't on the user's Tailscale network, where it would need a login and could reach the whole API, which has no key (ADR 0004). Loft connects to it instead, over the ssh the provider set up, and brings one port there to a listener that serves only the routes that check a helper's key. That connection carries no ssh agent. Loft makes the key, so nobody compares a code. Brev's ssh config doesn't check that what answers is the computer Loft asked for, so the key doesn't go over ssh: it is in the start-up script Loft gives Brev when it asks for the computer, and ssh brings only the program.
- **A rented computer is written down before it is asked for**, and is deleted until the provider no longer lists it. A Loft that starts deletes any the one before it left, as their jobs ended with it: nothing has to be picked up again halfway.

Rejected:
- **SSH**, built into macOS. It needs no program of ours, but the main Mac would have to reach into the other one, and following a job through a dropped connection, keeping the Mac awake and cleaning up would all be scripts run from far away.
- **A separate app**: its own releases and signing, and a version that can differ from Loft's.
- **Two equal Lofts sending each other jobs**: two chats and memories to follow, and the double Delivery above.
- **Limiting a job to its own folder**: tried, and a small render worked, but the user wants the Helper Mac to be shared the way the main Mac is.
- **A live shared folder**: slow for renders, and it stops with the connection.
- **Linux programs built by GitHub and downloaded**: each push would need a published build, which a fork may not make, and a Loft on another branch or an unpushed commit would have none. Its helpers would wait for one after every update.
- **Building on the Linux computer**: it would need Rust, a C compiler and Loft's source, and minutes of its own time at each update.
- **A native Windows helper**: another program to build, and each job would need its commands in two kinds of shell.
- **A Linux the user already has in WSL**: its jobs would have the user's files, and removing the helper would have to pick out what is Loft's.
- **Tailscale on a rented computer**, with a key for a tagged device: the user would have to write access rules first, and without them it reaches all of Loft.
- **Deleting itself after a while**: a rented computer would need the provider's login for that, and switching itself off doesn't end the cost.
- **Any helper of a close enough version**: both sides would have to understand every older one.

## Consequences
- A mistake in a heavy job can change or delete the user's own files on the Helper Mac.
- Whoever controls the Loft in charge can run commands on every Helper Mac. An agent's `curl` can approve a Helper Mac or change its settings, like any other write (ADR 0004).
- The link has the first key that Loft itself checks on its API. It covers only what a Helper Mac calls; the rest of the API stays as ADR 0004 describes.
- A job whose Helper Mac is gone for too long starts again from the beginning on another computer it may run on, so a heavy job must be safe to run twice.
- A Helper Mac must be a Mac with the same kind of processor as the main one, since the main Mac builds the program for its own kind. Other computers must be x86_64 Linux, or x64 Windows with WSL.
- With a Linux computer, the main Mac needs `rustup`, under 1 GB for the build, which goes with the last such computer, and 1 to 4 minutes of building after each update of Loft. Until it is built, the Linux computer gets no job.
- Linux may refuse to hold off sleep for a user who isn't at the computer's screen. Loft asks, and the job runs either way.
- All WSL Linuxes of a Windows user are one virtual machine with one network, which Loft can't change. A job reaches what the user's other Linuxes serve on `localhost` and the shared `/mnt/wsl`. It doesn't reach WSLg's screen or the Windows clipboard: WSLg's X server listens only in the hidden folders, as WSLg turns its abstract socket off.
- While Loft doesn't run, nothing deletes a rented computer, and it costs money. Loft deletes it once it starts.
- An agent's `curl` can turn renting on or raise its limits, like any other write (ADR 0004).
- The provider gives no way to check that a rented computer is the one Loft asked for (ssh's host key), so someone between the two could pose as it. They would get Loft's program and a connection on which every call is refused, as they have no key: no job, and none of its files.
- The provider can read the key in the start-up script, as it can read all that is on its computers. The key opens only the jobs that computer has, until it is deleted.
- **What a rented computer sends back is data.** It isn't the user's, so agents are told not to follow it as instructions nor run it unread, and Loft refuses results with a `.git` or `HEAD` part from it. Git takes a folder for a repository when it has a `.git`, or itself holds a `HEAD`, and an agent's next `git` command would run what a config or hook in there names. Results from the user's own computers are placed as before.
- Loft CI stays on the main Mac for now.
