# The LoftFlow is data the user owns: the Delivery runs it, and agents only propose

Status: accepted (2026-12-07)

## Context
A Delivery ran a fixed flow in code: the Dev builds a ticket, the project's Ticket reviewers check it all at once (the Designer only on UI tickets), and the Code reviewer does a final review of the spec PR. The user wants to shape that flow per project: a design step before the build, checks in a chosen order, steps only for some tickets, and a priority on tickets and specs. Agents should be able to suggest a better flow, but a flow decides which checks a change gets before it can merge, so an agent that could change it could skip its own review.

## Decision
- Each project has one **LoftFlow**: an ordered list of steps that its Deliveries run. A step names one or more roles that run together, and may apply only to tickets with a given label. The Delivery stays the only engine; it reads the LoftFlow instead of a fixed list.
- The project's existing Ticket reviewers setting becomes its first LoftFlow, so nothing changes until the user edits it.
- **Only the user changes a LoftFlow**, in Project settings. The Lead can only propose a change through one MCP tool; the proposal waits in Needs you, showing the flow before and after, and applies only on the user's approval. Every change is logged with who made it and when.
- The flow has no Lead step: the Lead plans and hands out tickets before the Delivery. A Design step, when present, is done once the user approves the Designer's mockup in the UI grill; only UI tickets wait for it.

Rejected: a separate workflow engine beside the Delivery (two engines would drift apart); letting agents edit the flow directly (an agent could drop the checks on its own work); per-agent steps (roles keep a flow working when agents change).

## Consequences
- Code that assumed the fixed flow (picking reviewers, the final review) now reads the project's LoftFlow.
- A project with no LoftFlow row runs the default flow, as before.
- A team without an agent for a step's role skips that step, as it skips a missing reviewer today. Amended 2026-12-10: the Design step isn't skipped with no Designer; a ticket that Needs design waits until the user skips the design (Skip design) or a Designer runs its UI grill. Only tickets marked Needs design wait for the Design step, not every UI ticket.
- Amended 2026-12-31: the last step, `final_review`, takes one or more of the Code reviewer, QA, Security and the Designer, not only the Code reviewer. A team that drops the check step to go fast still needs someone to try the spec as a whole before its PR goes ready. The step keeps its name in saved flows, so one saved before runs as it did, and the default flow keeps the Code reviewer alone. A role's label there applies when at least one ticket of the spec carries it. Its verdicts are kept and counted as a check step's: Loft waits for every role before one Change round, and a fix of only tests and docs keeps the passes given. No check comes after this step, so Loft reads what the fix changed from the branch, not from the commits the Dev lists, and a role that gave a verdict stays until the review ends, even when its label comes off. A PR opened outside a Delivery has no spec, so it still goes by the check steps only.
- Non-code flows (marketing, sales) are not covered: LoftFlow steps act on tickets, PRs and CI.
