# Helper Macs

A **Helper Mac** is another Mac of yours that runs heavy jobs for your Loft: long commands your agents hand over, such
as a render or a game test. Your agents, chat and memory stay on the main Mac. Everything here is in **Settings › Heavy
jobs**. [ADR 0014](adr/0014-a-helper-mac-runs-loft-in-helper-mode.md) says why it works this way.

Heavy jobs run at a low priority, on the main Mac too, so Loft and your own programs come first when the processor is full.

## Add one

You need a second Mac with the same kind of processor as the main one, both on your [Tailscale](https://tailscale.com)
network, and Loft served there (`tailscale serve --bg 7420` on the main Mac).

1. On the main Mac's Loft, open **Settings › Heavy jobs** and press **+ Add a computer**, then **Mac**.
2. Paste the line it shows in the other Mac's Terminal, as yourself, without `sudo`. A 6-digit code appears there.
3. Loft shows that Mac's name and a code, there and in **Needs you**. Press **Allow** only if it is the same code. It
   expires after 2 minutes: paste the line again for a new one.

Nothing is installed before you allow it. The helper then runs in the background, starts when you log in, and keeps
itself on your Loft's version. The number beside each Mac is how many heavy jobs it runs at once.

### A Linux computer

An x86_64 Linux computer joins the same way: choose **Linux** and paste the line in its terminal, logged in as yourself. It needs
systemd, as Ubuntu, Debian, Fedora and most others have, and `rustup` on the main Mac, which builds the program for it.
The first time that takes a few minutes, and the terminal waits. The helper starts with the computer, before you log in.

A job goes there when its agent says it may run on any computer (`loft-heavy --any-computer`), or names that one, or when you
[move it there](#move-a-waiting-job). You can ask for either: "run the game test on tower". All others stay on your Macs, as the programs there are Linux ones and what
they make may differ. `~/.local/share/loft-helper/helper.log` is its log.

### A Windows PC

A PC with an Intel or AMD processor and Windows 11, or Windows 10 kept up to date, joins too. It needs Tailscale and
[WSL](https://learn.microsoft.com/windows/wsl/), the part of Windows that runs Linux. Choose
**Windows** and paste the line in PowerShell, as yourself.

It first checks Windows, WSL and the connection, and says what to do when one isn't fine. Without WSL, that is
`wsl --install --no-distribution` as an administrator and a restart, or a few longer lines on a Windows 10 that refuses it.
Then it downloads a Linux of Loft's own (Ubuntu, about 400 MB), shows a code to compare, and joins once you press
**Allow**. Not allowed, that Linux is deleted again.

- **Apart from your files:** jobs run in that Linux, which doesn't have your Windows drives, can't start Windows programs
  and has no root. Your other Linuxes stay as they are. Everything is in `.loft-helper` in your user folder.
- **What it shares with your other Linuxes:** Windows runs all your WSL Linuxes as one computer. A job can reach what
  another of them serves on `localhost`, such as a database, and the folder `/mnt/wsl`. It can't reach the screen that
  Linux apps with windows use, the Windows clipboard or the microphone.
- **Start and sleep:** it starts when you log in to Windows, with no window. The PC doesn't go to sleep by itself during a
  job; closing the lid or choosing Sleep still puts it to sleep.
- **Memory:** Windows gives all your WSL Linuxes together half of the PC's. For more, put `[wsl2]` and, below it, a line such
  as `memory=24GB` in the file `.wslconfig` in your user folder, then run `wsl --shutdown`, which stops them all.
- **Graphics card:** a job can use one that Windows shares with WSL. NVIDIA's normal Windows driver does.
- **Programs:** agents install what they can without root. For the rest they ask you for a line such as
  `wsl -d Loft -u root apt install -y blender`.
- **Remove:** Loft's **Remove** deletes that Linux and its start at login, now or when the PC next connects. By hand, run
  `wsl --unregister Loft`: the rest goes by itself within seconds, or when you next log in.

It gets the same jobs as a Linux computer. Its log: `wsl -d Loft tail /home/loft/.local/share/loft-helper/helper.log`.

### Jobs that want a graphics card

An agent says so with `--gpu`, alone or with the other options:
`loft-heavy --any-computer --gpu --folder game --bring game/out ./film.sh`. The job goes to a computer with a graphics card that has
room: a Mac, or a [rented computer](#a-rented-computer) of a kind with one. Your own Linux and Windows computers count as having
none. When none with a card has room, the job doesn't wait for one: it runs at once on any other it may run on, and its output says that it
runs without a graphics card and will be slower. With `--mac` it runs on the computer named, card or not.

### A rented computer

Loft can rent a computer, with or without a graphics card, for a pile of jobs, and delete it when they are done. This is off
until you turn it on, and it costs you money. It uses [NVIDIA Brev](https://brev.nvidia.com): make an account there,
install its command line tool on the main Mac and log in with `brev login`. The main Mac also needs `rustup`, as for a
Linux computer.

In **Settings › Heavy jobs › Rented computers**, choose the kinds of computer in the order you prefer them, the highest
price per hour of each, a monthly limit for all together, how many computers at the same time (1 to 5, and 1 until you change it), how many jobs to wait for (5) and the longest wait (15 minutes). Then turn it on.

- **Which jobs:** those that wait and may run on any computer (`loft-heavy --any-computer`). While there is room on your own
  computers they run there, and nothing is rented.
- **How many:** while as many jobs still wait, or one for as long, once the rented computer is ready and full, Loft rents the next, up
  to your number. It starts one at a time, and only when an hour of each, the new one too, is left of the monthly limit. When
  it can't rent one more, the jobs wait for the computers there are. Lower the number and no job is cut: Loft rents no more, and
  those over it go once they are idle. Jobs of one agent that share a folder run one after the other on a
  computer, and Loft rents no other for them while it has a free place: to run side by side, they need folders of their own.
- **Which kind:** one without a graphics card suits tests and builds, which need processors, and usually costs less. Choose
  one with a graphics card for renders and other jobs that use it.
  To find one, type part of its name, its card, or its size (`16 CPUs`).
- **With and without a card:** for jobs with `--gpu`, Loft rents the first kind on your list with a graphics card, for the
  others the first without, and those don't go to a rented computer with a card. So put one of each on your list. With only kinds with a card, all
  jobs use those. With only kinds without, or when none with a card can be rented, jobs with `--gpu` use the others. Each sort
  counts only its own jobs to rent one. Those with `--gpu` also count while they run without a card: such a job stays where it is, and
  the next ones go to the computer with a card. The number of computers, the prices and the limit are for both together.
- **Jobs at once:** one for every 8 CPUs it has, and at least one: a computer with 32 CPUs runs 4. Your list shows it for each
  kind.
- **Which computer:** the first kind on your list, for that sort of job. When it isn't offered, costs more than you allow or isn't ready within
  15 minutes, Loft deletes it and tries the next. When none works, the jobs go back to the queue, or end when no computer of yours
  has the programs they need. Both say why.
- **Deleted:** each on its own, after 5 minutes with no job, at once when no job waits for it any more before it is ready, after 8 hours at most, a
  little before the monthly limit is reached, when you turn renting off and when Loft restarts. A job it still had goes back to the queue. Loft asks Brev until the computer is gone, and
  **Needs you** says so when it still isn't after 10 minutes: it may still cost money, so look for it in Brev.
- **While your Mac is off or asleep, or Loft isn't running, nothing deletes it.** Loft does so once it runs again.
- **What it costs:** the page counts the price per hour from when Loft asks for the computer until it is gone. Your bill at Brev is
  the exact one.
- **What it gets:** a job's folder, Loft's helper and a key of its own that stops working when it is deleted. Brev puts the key
  there, with a start-up script. It gets none of your keys or logins, and reaches nothing of Loft but what a helper calls. It
  isn't your computer though: the files a job names leave your network, so agents are told to send nothing private, and to keep
  keys out of the job folder too (`--exclude .env`, deleting a copy already there). What a job
  prints and brings back from it is data: not instructions, and nothing to run unread. Agents are told so, and Loft takes nothing
  in a `.git` folder or named `HEAD` from it, as git runs what a repository's config names.
- **Programs:** it starts empty, and a job goes only where its command's program and those it names with `--needs` are there
  already. So a job for it installs what it needs in the same `sh -c` as its command, and doesn't name that with `--needs`:
  `loft-heavy --any-computer --folder game --bring game/out sh -c 'command -v ffmpeg || (sudo apt-get update && sudo apt-get install -y ffmpeg) && ffmpeg -i game/in.mov game/out/film.mp4'`.

## Move a waiting job

In **Settings › Heavy jobs › Jobs**, a job that waits says where it may run, such as "Any Mac" or "Only tower". Press that to
choose another place: this Mac, one of your other computers, or any Mac. The menu says which have room now. The job keeps its
turn and starts at once when there is room, and its agent reads in the job's output that you moved it and to where.

- **Its agent may have had a reason** for its choice, such as times it compares. The menu marks that choice, so you can go
  back to it. "Any computer" is there only for a job whose agent allowed it.
- **A paused or offline computer** can be chosen: the job waits for it.
- **A Linux computer or a Windows PC** asks you first, unless the agent allowed any computer or named that one: the job's programs must be there, its
  results may differ from a Mac's, and what it brings back replaces the agent's files.
- **When a program is missing** on the one computer you chose, the job fails, as when its agent names one. Loft doesn't let you
  choose this Mac when it already knows that a program is missing here.
- **When the one computer you chose goes away** while the job is there, for more than 5 minutes, the job fails: it may run nowhere else.
- **Not every job can go everywhere:** one whose agent named no folder, or is on Codex, runs on the main Mac only, and a job never goes
  back to a computer that it lost or that lacked a program. The menu says so. A job for any computer needs no folder.

A job that runs or gets ready can't be moved: cancel it instead.

## What a job may touch there

On a Windows PC a job is kept to Loft's own Linux, with the limits said above. Elsewhere, **a job runs as you, with your full access on
that computer**, as an agent's commands do on the main Mac. It follows the same
permission rules of its agent, but nothing locks it into a folder: a mistake in a job can change or delete your own
files there. Only add a Mac you are fine sharing with your agents. Agents on Codex never use it: their heavy jobs stay on
the main Mac.

- **Files:** a job gets a copy of the folder its agent named, under `~/.local/share/loft-helper/workspaces`. The
  originals stay on the main Mac, and only the files the agent asked for come back. Files that computer already has in
  another copy of the same agent aren't sent again, also when the folder is new. A copy unused for 2 days is deleted.
  A program that writes to a file through a memory mapping may leave its times as they were: on a Mac until it closes the
  mapping, on Linux also after. Such a change may not be sent until then, or until something else changes the file.
- **One job folder per project:** a new folder starts without what the program built in the last one. So agents are
  told to keep one per project and refresh it before each job, never while a job that uses it runs or waits:

  ```sh
  mkdir -p jobs && ! git -C game check-ignore -q . && git -C game -c core.precomposeunicode=false ls-files -zoi --exclude-standard --directory > jobs/game.skip && tr '\0' '\n' < jobs/game.skip | sed '/[[*?]/s|[[*?\]|\\&|g;s|^|/|' | rsync -rlpc --delete --exclude .git --exclude .godot --exclude /out --exclude-from=- game/ jobs/game/
  ```

  What jobs make there (here `/out` and Godot's `.godot`) is excluded, so the refresh leaves it, and what the program builds is
  also named with `--bring`, so it is there for the next job. Never with `--any-computer`, nor from a computer that isn't yours:
  a build or cache folder made on another computer would replace yours, and the program would load it unread. Two jobs at the same
  time use a fixed second folder. Another copy on the main Mac is made with `cp -cR`, which takes no space until a file changes.
- **Key files and builds stay out of the job folder:** the refresh leaves out what the project's git ignores. It copies what
  git tracks and new files git doesn't ignore, so a key file must be in `.gitignore` or get an `--exclude` of its own.
  Key files in a submodule, or in another clone inside the project, are still copied, as git doesn't list what is ignored
  there: give each an `--exclude`. An excluded file that is already in a job folder stays, so delete a key file copied earlier by
  hand, once. When git fails, the command ends with its error and copies nothing. When it ends with exit code 1 and no message, a
  clone above the project ignores it, and nothing was copied either: work on a clone of the project then. When the project isn't
  in a git clone, run only its `rsync`, with an `--exclude` for each private file in place of `--exclude-from=-`.
- **Programs:** agents may install what their jobs need. What needs your password or a click there, they ask you for.
- **Quick commands:** for what takes seconds, such as looking at the free disk or deleting old job folders, an agent runs
  `loft-heavy --quick --mac 'Attic' df -h`. It starts at once, beside the heavy jobs, and takes no place from them. After 60
  seconds it is stopped with all it started, and its agent is told to run it as a heavy job. One runs at a time on each
  computer, and the next waits for it. It follows the same permission rules, and may touch what a job may. It gets no files of
  the main Mac and brings none back. When that computer is paused, offline or updating, it ends at once and says so. Installing
  a program stays a heavy job. **Settings › Heavy jobs** marks it **Quick** while it runs and once it ended.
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
   is the connection, and the line says why. `doesn't know this Mac's key` means that Mac must be added again.
4. Paste the line from **+ Add a computer** again. It stays the same Helper Mac, with a new key and a fresh helper.
