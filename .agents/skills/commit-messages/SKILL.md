---
name: commit-messages
description: Write or revise Poirot Git commit subjects and bodies using Conventional Commits.
---

## Commit messages

Use a Conventional Commit subject that names the behavior changed, such as `fix(io): preserve table totals functions on export`. A subject is sufficient when it explains a simple change fully.

When a change needs context, explain the observable problem, the change, and the evidence for it in the body. Assume the reader knows Excel at a high level and is reading this commit without its issue, PR, or diff. Introduce any feature detail needed to understand the change. If an internal component matters, explain its role in the workbook operation before naming it. Use durable names from the workbook, specification, or code. Omit ephemeral board IDs and planning shorthand.
