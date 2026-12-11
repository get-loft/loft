# Loft CI closes a Delivery's tickets; the repo's CI on GitHub is checked once, on the ready PR

Status: accepted (2026-12-11)

## Context
A Delivery waited for the repo's CI on GitHub for every ticket. Measured on 23 spec PRs in December 2026: one GitHub run took 15 to 29 minutes in Loft's own repo (Windows the slowest), 40% of the runs were cancelled by the next push, the QA held its verdict until the run was green, and the Dev, the QA and the Code reviewer each ran the same lint, type checks and tests again in their own clones. In a customer's repo the heavy jobs skip draft PRs, so the full suite first ran when the spec PR was ready, and the Code reviewer ran it by hand on every final round. Every one of those runs spends Actions minutes, and none of them is on a machine Loft controls. Loft must stay usable by many customers: it can't require Docker, and it runs on macOS, Linux and Windows.

## Decision
- A project can have a **CI recipe**: a small file in its repo listing the commands that check it, the ones that prepare the machine apart from the ones that check the code. It is optional. A project without one works as before, on the repo's CI on GitHub.
- With a recipe, **Loft CI** runs it itself, as a **CI run**, on every submit of a ticket, in a checkout of its own at the exact commit, on the machine Loft runs on, with no container. A ticket closes on its reviewers and a green CI run. The repo's CI on GitHub is followed once, on the ready PR. A project can still choose to wait for GitHub's CI on every ticket.
- A CI run is recorded for the exact content of the code and the recipe it ran, not for a commit, so the same content is never run twice, and agents read the result instead of running the suite again.
- **Loft trusts only its own record.** It publishes each CI run to GitHub as a commit status so people and other Lofts see it, and never reads that status back to close a ticket: anyone with the token can write one.
- **The recipe changes only with the user's approval.** Loft reads it from the base branch. A change to it travels in the spec PR like any file, and takes effect only once the user approved its diff in Needs you, so an agent can't make its CI pass by removing a command.
- Loft never edits the repo's workflows. To stop GitHub spending minutes on every push, the Lead proposes a PR that makes the heavy jobs skip draft PRs, and the user decides.

Rejected: a self-hosted GitHub Actions runner (the runs stay inside Actions, exposed to its pricing, and Loft still only polls); requiring containers (not every customer has Docker, and on Windows it needs WSL2); keeping the recipe in Loft like the LoftFlow (each Loft on a team would have its own, and it wouldn't change with the code); waking the reviewers only after a green CI run (it delays every review to save the few that fail).

## Consequences
- A failure only another operating system shows (7 of the 11 CI failures measured in Loft's repo were Windows-only) is found on the ready PR, not on the ticket. Projects that can't accept that keep GitHub's CI per ticket.
- The machine is not a clean one: a CI run reuses the dependencies of the Delivery's earlier runs. A failed run is repeated once from scratch before it opens a Change round, and the checkout is deleted when the Delivery ends.
- CI runs share the machine with the agents: one runs at a time, and a run a newer submit replaced is cancelled.
- A CI run that fails because of the machine (a missing command, a service that doesn't start, a timeout) stalls the Delivery for the user instead of sending the Dev a Change round.
- Loft now holds clones of projects itself, outside any agent's workspace: the Sweep and Clean must know them.
- Hosted Lofts, where a team shares one machine, need a queue across its members and a way to run without sudo. That is left to a later decision.
