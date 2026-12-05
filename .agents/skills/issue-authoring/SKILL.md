---
name: issue-authoring
description: Write or revise descriptive Poirot issues, including bug reports, proposed improvements, and performance investigations.
---

## Title and problem

Name the operation and the specific failure, improvement, or question in the title. Assume the reader knows Excel at a high level and opens the issue without the related PR, conversation, or knowledge of how Poirot implements the feature.

Introduce the workbook or workload from scratch. Give the smallest example that makes the problem visible. For a bug, supply the inputs, steps, observed result, and expected result. For an improvement, explain what happens today, what could improve, and what behavior must survive. Introduce an internal term only when the reader needs it, and explain its job in the operation. A related issue can supply history after the problem is clear.

For example, consider a workbook with 3 in A1 and 7 in B1. Two cells contain `=LET(rate,A1,rate*2)` and `=LET(cost,B1,cost*2)`. Each formula names an input and doubles it. The results should be 6 and 14. When saving the workbook, Poirot could reuse the analysis of which name refers to which input. The exported formulas must still say `rate` and `A1` in the first cell and `cost` and `B1` in the second. That example explains both the opportunity and what an incorrect implementation could lose.

## Success criteria

Use H2 headings suited to the issue, usually `## Problem` and `## Acceptance criteria`. Give a maintainer an observable way to decide whether the issue is resolved. Identify the cell value, saved record, error, or measurement to check and where the expectation comes from. When evidence comes from source inspection or a proposed experiment, say what still needs verification.

For a performance question, identify the workload expected to benefit, a control, and what to measure. For example, compare saving a sheet of copied formulas with saving one of mostly distinct formulas. Count parses and measure export time and retained memory, then check the saved formulas and recalculated values so the comparison covers equivalent work.
