---
name: pr-authoring
description: Write or revise Poirot pull request titles and descriptions for reviewers who know Excel at a high level and are new to the feature implementation.
---

## Pull request descriptions

Write for someone opening this PR without the issue, prior conversation, or knowledge of Poirot’s architecture. Assume high-level familiarity with Excel. Introduce the relevant workbook behavior before its internal representation, and explain the role of any implementation detail the reviewer needs.

Give the PR a Conventional Commit title that names the change. Use durable workbook, specification, and code terminology in the description and in any proposed tests or code comments. Leave ephemeral board IDs and planning shorthand out of the diff and description.

Open directly with the problem in an unheaded paragraph. Describe what the reader can observe and what should happen. For a nontrivial change, introduce a self-contained example. Supply the inputs, formula or file record, and expected and faulty outcomes. A reader should be able to follow it without opening a fixture or knowing a previous discussion.

Follow the opening with two H2 headings, in order. In both sections, prefer bullets when several distinct changes or checks are easier to scan. A single point can stay in prose.

- `## Changes` — Explain how the diff addresses that problem. Introduce internal types or APIs only where they clarify the behavior or scope.
- `## Correctness` — Explain what makes the change trustworthy. Identify the source of the expected result, what the tests actually observe, and which failure they would catch. Mention relevant scope limits, controls, or unverified behavior. Distinguish inspecting XLSX records, reopening a workbook in Poirot, and running it in Excel.

For example, to explain preserving a totals function, start with a table named Sales containing a Revenue column with values 6 and 14. Choosing Sum displays 20. The worksheet formula computes that value, while the table column's `totalsRowFunction="sum"` records the author's choice. An export can lose the attribute and still display 20. A regression that checks both the exported attribute and the recalculated cell detects that loss.
