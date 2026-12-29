# What is Disposable is decided by where it is, and Clean's locks never stop the user

Status: accepted (2026-12-12)

## Context
Agents keep debug and test output in `scratch/<ticket>/`, which was meant to be thrown away. Loft still looked inside it: a `scratch/` entry holding a git repo was deleted only when the Check found nothing unpushed. That rule was patched three times in a month, and each patch added a case. Measured on one machine in December 2026: 51 of 52 `scratch/` entries held git repos, every one a fake repo a test made (no remote, or an invented one), so all of them were locked in Clean, with no way to delete them there, and 5.3 GB stayed. The Sweep meanwhile deleted the same folders after a week with no check, so the user had less power than the automatic cleanup.

More than half of what Loft kept on disk (38 GB) was listed nowhere: the agents' Simulator devices (16 GB) and their transcripts (4 GB).

## Decision
- Everything Loft keeps on disk has one kind, set by where it is, never by what is in it:
  - **an agent's work**: clones and worktrees. They go only when the Check says nothing would be lost.
  - **Disposable**: `scratch/` entries, build output, the data of an agent's Simulator device, Loft CI's checkout. They go without a Check, whatever they hold.
  - **kept**: `notes/` and chat uploads. Loft never deletes them by itself.
- The Sweep deletes what is Disposable when its cycle ends, an event Loft knows for sure: a `scratch/<n>` when the Delivery closes ticket `n`, a device's data and Loft CI's checkout when the Delivery ends. What has no such event goes by the days in Settings → Disk.
- A lock in Clean protects against accidents, not against the user. What a Check locks can be deleted with Delete anyway, after a confirmation that lists what would be lost. The locks with no override are on what is in use: an agent in a run, what a CI run is using, a running Loft's data.
- A worktree's Check looks only at what deleting the worktree would lose (uncommitted and ignored files in it). Branches and stashes live in its clone, and that clone's Check answers for them.
- Clean and Settings → Disk list everything Loft made, inside and outside the workspaces.

Rejected: checking git inside `scratch/` and teaching the Check to tell a fake repo from a real one (three patches went that way, and a wrong guess either locks junk or deletes work); a size cap that makes Loft delete to fit (it would have to choose what to lose, maybe in the middle of a run); one git history shared by the agents of a project (the clones would depend on each other, and reviewers now commit too); a "test environment" Loft manages for every project (only Loft's own repo needs a second Loft to test; it gets a test kit in its repo instead).

## Consequences
- Work an agent leaves in `scratch/` is lost when its ticket closes. The agents' prompt says where work goes, and nothing else protects it.
- With Delete anyway the user can delete commits that exist nowhere else. The confirmation names them first.
- After a Delivery, an agent's device boots from empty: about 25 s instead of 4 s, and the app and any login in it are gone.
- A new kind of thing Loft creates on disk must say which of the three kinds it is and be listed in Clean. Loft CI's checkout is the first built that way.
- The data folders of other Lofts on the machine are listed in Clean and never swept: a Loft can't know whether another one still uses them. One whose Loft holds its lock (ADR 0005) is never deleted, not even with Delete anyway; one with no lock file, which a Loft from before the lock may have open, goes only with Delete anyway (#897).
