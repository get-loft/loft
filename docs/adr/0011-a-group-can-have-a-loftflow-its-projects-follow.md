# A group can have a LoftFlow its projects follow

Status: accepted (2026-12-10). Amends [ADR 0009](0009-loftflow-is-data-the-user-owns.md).

## Context
ADR 0009 gave each project one LoftFlow, and a project with no LoftFlow row ran the default flow. A group often works in many repos (Dineout has seven), and they should all travel the same way. Copying one flow into each project, and then keeping the copies in step, was the only way to do that. A group is only a label on agents: it owns no projects (glossary), and a Delivery already has a group, its planner's.

## Decision
- A group can have one LoftFlow, stored under the group's name. A Delivery runs its project's own LoftFlow when the project has one, else its own group's LoftFlow, else Loft's default flow. Where two groups work in one project, each Delivery runs its own group's flow.
- A project has its own LoftFlow only when the user makes one ("Change for this project only", which starts from a copy of the group's). Otherwise it **follows** its group's flow, and a change to that flow reaches it at once. "Use Dineout's flow" removes a project's own flow, so it follows again.
- When a group's flow is first saved, projects that already have their own keep it. Save asks once whether to make them follow.
- The flow belongs to the group, not to its Lead. Replacing or removing the Lead changes nothing. The Lead can only propose a change to its own group's flow, which the user approves (as ADR 0009 says for projects).
- A group's flow stays under its name while no agent has that group, and applies again if the group comes back, until the user removes it.

Rejected:
- The group always wins, with no project override: one odd repo would then need a second group.
- A flow owned by the Lead: a group with no Lead could have no shared flow, and every Lead swap would need a move.
- A "copy to these projects" dialog: following replaces it.

## Consequences
- Every place that reads a project's flow (the checks, the Design step, the final review) asks for the flow of a project in a Delivery's group, not of the project alone.
- Project settings show which flow a project runs: its own, or its group's ("Follows Dineout's flow").
- A project's Changes log no longer holds every change that reaches it: a change to its group's flow is logged on the group.
- Groups are still labels: renaming a group means its flow stays under the old name until the user moves it.
