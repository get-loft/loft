# Helper Macs

A **Helper Mac** is another Mac of yours that runs heavy jobs for your Loft: long commands your agents hand over, such
as a render or a game test. Your agents, chat and memory stay on the main Mac. Everything here is in **Settings › Heavy
jobs**. [ADR 0014](adr/0014-a-helper-mac-runs-loft-in-helper-mode.md) says why it works this way.

## Add one

You need a second Mac with the same kind of processor as the main one, both on your [Tailscale](https://tailscale.com)
network, and Loft served there (`tailscale serve --bg 7420` on the main Mac).

1. On the main Mac's Loft, open **Settings › Heavy jobs** and press **+ Add a Helper Mac**.
2. Paste the line it shows in the other Mac's Terminal, as yourself, without `sudo`. A 6-digit code appears there.
3. Loft shows that Mac's name and a code, there and in **Needs you**. Press **Allow** only if it is the same code. It
   expires after 2 minutes: paste the line again for a new one.

Nothing is installed before you allow it. The helper then runs in the background, starts when you log in, and keeps
itself on your Loft's version. The number beside each Mac is how many heavy jobs it runs at once.

### A Linux computer

An x86_64 Linux computer joins the same way: paste the same line in its terminal, logged in as yourself. It needs
systemd, as Ubuntu, Debian, Fedora and most others have, and `rustup` on the main Mac, which builds the program for it.
The first time that takes a few minutes, and the terminal waits. The helper starts with the computer, before you log in.

A job goes there when its agent says it may run on any computer (`loft-heavy --any-computer`), or names that one. You can
ask for either: "run the game test on tower". All others stay on your Macs, as the programs there are Linux ones and what
they make may differ. `~/.local/share/loft-helper/helper.log` is its log.

## What a job may touch there

**A job runs as you, with your full access on that Mac**, as an agent's commands do on the main Mac. It follows the same
permission rules of its agent, but nothing locks it into a folder: a mistake in a job can change or delete your own
files there. Only add a Mac you are fine sharing with your agents. Agents on Codex never use it: their heavy jobs stay on
the main Mac.

- **Files:** a job gets a copy of the folder its agent named, under `~/.local/share/loft-helper/workspaces`. The
  originals stay on the main Mac, and only the files the agent asked for come back. A copy unused for 2 days is deleted.
- **Programs:** agents may install what their jobs need. What needs your password or a click there, they ask you for.
- **Sleep:** the Mac is kept awake while it runs a job, on battery too, and sleeps as usual otherwise. Closing the lid or
  choosing Sleep still puts it to sleep.

## Pause or remove it

- **Pause** keeps the Mac for yourself or saves its battery: the running job finishes, and it gets no more until you
  press **Resume**.
- **Remove** stops it being a Helper Mac at once. Its running job starts again on another Mac, or fails if it was only
  for that one. Loft's helper, its key, its background service and the agents' workspaces are deleted from it, now or
  when it next connects. The programs agents installed stay.

To clean it up by hand, such as when it can't connect any more, run this in its Terminal:

```sh
~/.local/share/loft-helper/loft helper remove
```

## When it stays offline

A job goes on there when the connection drops. Back within 5 minutes, Loft picks it up where it was; after that, the
job starts again on another Mac, or fails if it was only for that one. So nothing is stuck while you look:

1. Is it on, awake and logged in? The helper starts when you log in, not before.
2. Is Tailscale connected on both Macs? Open your Loft's Tailscale address in a browser on the Helper Mac: if Loft
   doesn't open there, the helper can't reach it either. On the main Mac, `tailscale serve status` should list Loft.
3. Read the end of its log, on the Helper Mac: `tail ~/Library/Logs/loft-helper.log`. `can't reach` or `doesn't answer`
   is the connection. `doesn't know this Mac's key` means that Mac must be added again.
4. Paste the line from **+ Add a Helper Mac** again. It stays the same Helper Mac, with a new key and a fresh helper.
