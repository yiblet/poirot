---
name: commit-authoring
description: Write or revise Poirot commit messages and pull request descriptions for readers familiar with spreadsheet specifications and new to the codebase.
---

## Commit messages

Use a Conventional Commit subject that names the behavior changed. When the reason needs explanation, use the body to describe the observable problem, the change, and the evidence for it. Keep a simple change to a subject when that explains it fully.

Use durable names from the workbook, specification, or code in commits, PRs, tests, and comments. Leave ephemeral board IDs and planning shorthand in the board itself.

## Pull request descriptions

Use these three H2 headings, in order.

- `## Problem statement` — Describe what the reader can observe and what should happen. For a nontrivial change, introduce a self-contained example. Supply the inputs, formula or file record, and expected and faulty outcomes. A reader should be able to follow it without opening a fixture or knowing a previous discussion.
- `## Changes` — Explain how the diff addresses that problem. Introduce internal types or APIs only where they clarify the behavior or scope.
- `## Correctness` — Explain what makes the change trustworthy. Identify the source of the expected result, what the tests actually observe, and which failure they would catch. Mention relevant scope limits, controls, or unverified behavior. Distinguish inspecting XLSX records, reopening a workbook in Poirot, and running it in Excel.

For example, to explain preserving a totals function, start with a table named Sales containing a Revenue column with values 6 and 14. Choosing Sum displays 20. The worksheet formula computes that value, while the table column's `totalsRowFunction="sum"` records the author's choice. An export can lose the attribute and still display 20. A regression that checks both the exported attribute and the recalculated cell detects that loss.
