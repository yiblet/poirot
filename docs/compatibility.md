# Excel compatibility

Poirot reads, edits, calculates and writes XLSX workbooks, and reads BIFF8 XLS
files (Excel 97–2003). It targets modern Excel, including dynamic arrays, with
partial compatibility.

Current evaluator compatibility work covers [missing worksheet functions](#remaining-function-gaps)
and [structured table references](#formula-evaluation). Iterative circular calculation
and external workbook links are [compatibility non-goals](#compatibility-non-goals).

Function availability, calculation results and file preservation need separate
checks. A supported function may have unsupported inputs or behavior, and saving
can omit workbook features such as charts and macros. Use the sections below to
check your model, then [validate it with representative inputs](#checking-your-workbook).

- [Supported functions](#supported-functions)
- [Regex backends](#regex-backends)
- [Formula evaluation](#formula-evaluation)
- [Compatibility non-goals](#compatibility-non-goals)
- [Calculation settings](#calculation-settings)
- [Internationalization](#internationalization)
- [File support and preservation](#file-support-and-preservation)
- [Checking your workbook](#checking-your-workbook)
- [Reporting and maintaining compatibility](#reporting-and-maintaining-compatibility)

## Supported functions

Poirot implements **503 of 521 function names (96.5%)** in Microsoft's
[alphabetical function index](https://support.microsoft.com/en-us/excel/excel-functions-alphabetical),
as counted on 2026-10-26. This counts names across Excel versions, including
aliases; it does not measure workbook compatibility.

| Excel category | Implemented / listed names | Availability |
| --- | ---: | ---: |
| Compatibility (legacy names) | 40 / 40 | 100% |
| Database | 12 / 12 | 100% |
| Date and time | 25 / 25 | 100% |
| Engineering | 54 / 54 | 100% |
| Financial | 55 / 55 | 100% |
| Statistical | 111 / 111 | 100% |
| Math and trigonometry | 80 / 80 | 100% |
| Lookup and reference | 37 / 40 | 92.5% |
| Information | 20 / 22 | 90.9% |
| Text | 47 / 50 | 94.0% |
| Logical | 19 / 19 | 100% |
| Add-in and Automation | 1 / 3 | 33.3% |
| Cube | 0 / 7 | 0% |
| Web | 2 / 3 | 66.7% |
| **Total** | **503 / 521** | **96.5%** |

### Remaining function gaps

The remaining functions require workbook data or application services such as
stored phonetic annotations, PivotTable data and external services. They are
`INFO`, `PHONETIC`, `GETPIVOTDATA`, `WEBSERVICE`, `STOCKHISTORY`,
`TRANSLATE`, `DETECTLANGUAGE`, `IMAGE`, `CALL`, `REGISTER.ID`, `RTD`,
`CUBEKPIMEMBER`, `CUBEMEMBER`, `CUBEMEMBERPROPERTY`, `CUBERANKEDMEMBER`,
`CUBESET`, `CUBESETCOUNT` and `CUBEVALUE`.

### Function-specific limits

These available functions have restrictions that may affect your workbook:

| Functions | Supported behavior and limits | Tests |
| --- | --- | --- |
| `AGGREGATE` | Supports `function_num` 1–19, `options` 0–7, references, arrays and arrays of `k` values for rank, percentile and quartile functions. Three-dimensional references are refused. Options 1, 3, 5 and 7 exclude filtered and manually hidden rows from references; options 0, 2, 4 and 6 include them. Calculated arrays do not retain row visibility. This follows [Microsoft’s option table](https://support.microsoft.com/en-us/excel/functions/aggregate-function) and a [published Excel table-reference experiment](https://andrewmoss.me/how-does-excel-handle-unfiltered-and-hidden-rows/), which does not record an Excel build. | [Aggregate tests](https://github.com/yiblet/poirot/blob/master/tests/eval_aggregate.rs) |
| `SHEETS`, `ISFORMULA`, `FORMULATEXT` | `SHEETS` counts worksheets; chart, macro and dialog sheets are unsupported. `ISFORMULA` and `FORMULATEXT` inspect stored or scenario-edited formula text without calculating the referenced formula, and update when that text changes. | [Formula metadata tests](https://github.com/yiblet/poirot/blob/master/tests/eval_formula_metadata.rs) |
| `CELL` | Requires an explicit reference; ranges use the upper-left cell. Supports `address`, `row`, `col`, `contents`, `type`, `prefix`, `format`, `color` and `parentheses`. Format requests accept recognized format strings only; `parentheses` always returns 0, even for formats using parentheses. Other formats, filename, protection and width are unsupported. | [Cell information tests](https://github.com/yiblet/poirot/blob/master/tests/eval_cell_information.rs) |
| `GROUPBY` | Supports builtin aggregators and named unary `LAMBDA` reducers, including vectors supplied with `HSTACK` or `VSTACK`, over each selected group. Inline lambda expressions inside reducer vectors are unsupported. Sort by grouping fields or aggregate values. | [Grouping tests](https://github.com/yiblet/poirot/blob/master/tests/eval_grouping.rs) |
| `PIVOTBY` | Groups rows and columns with multiple grouping fields, multiple value columns and an aggregator, such as `SUM` or a unary `LAMBDA`. A single value column also supports horizontal and vertical reducer vectors. Supports totals, sorting by fields or aggregate values, filtering and relative modes 0–4 for `PERCENTOF` or a two-argument `LAMBDA`. With multiple value columns, each column group lists the measures in source order. Column subtotal and grand-total cells are empty in that layout. `field_headers=0` uses all rows as data; `1` skips the first row; `2` generates field labels and `3` publishes source labels. Automatic mode detects source headers and displays the column grouping labels. Reducer vectors with multiple value columns are unsupported. | [Pivot tests](https://github.com/yiblet/poirot/blob/master/tests/eval_pivotby.rs) |
| `FILTERXML` | XPath paths with simple predicates return a vertical array; numeric/date text uses the evaluation locale. Unrestricted XPath, DTDs and namespace prefixes that change meaning within a document are unsupported. Input, query and output limits apply even without application quotas; see the [query contract](https://github.com/yiblet/poirot/blob/master/crates/poirot-functions/src/text/xml/query.rs). | [XML tests](https://github.com/yiblet/poirot/blob/master/tests/eval_filterxml.rs) |

## Regex backends

By default, `REGEXTEST`, `REGEXEXTRACT` and `REGEXREPLACE` use the
[Rust regex engine](https://docs.rs/regex/1.13.1/regex/).
Enable the `pcre2` feature for PCRE2 semantics on native targets. Cargo features
are additive: any dependency enabling `pcre2` selects PCRE2 and its C dependency.

Rust regex rejects lookarounds, backreferences, recursion and PCRE2 directives as
pattern errors (`#VALUE!`, catchable by `IFERROR`). Its global iteration skips
PCRE2's nonempty retry after an empty match: replacing `(?:|a)` with `x` in `a`
returns `xax`, compared with PCRE2's `xxx`. Captures, numbered replacement groups,
occurrence selection, Unicode case matching and caller resource admission remain
available; pattern syntax and Unicode tables can produce other engine differences.

With Rust regex, `heap_kib` bounds compiled-program size. PCRE2's backtracking
`match_steps` and `depth` guards do not apply to Rust's finite-automata engine.
Pattern-size refusals remain operational failures. Prepared snapshots from a
different backend are rejected or discarded according to the restore policy;
authored source remains portable.

## Formula evaluation

| Feature | Supported behavior and limits | Tests or API |
| --- | --- | --- |
| Cell and range references | Supports single cells, ranges, sheet-qualified references, whole rows, whole columns and defined names. | [Reference tests](https://github.com/yiblet/poirot/blob/master/tests/eval_reference_ranges.rs), [name tests](https://github.com/yiblet/poirot/blob/master/tests/eval_qualified_names.rs) |
| Local bindings | `LET` evaluates up to 126 bindings once in source order and retains reference and array values for the final expression. An unused binding's worksheet error stays local to that binding, as observed in Excel 2024. | [Local binding tests](../tests/eval_let.rs), [Excel 2024 observations](https://www.helpaso.net/course/e_function/logical/let/) |
| Formula-defined functions | `LAMBDA` creates a callable with lexical captures. Append an argument list to invoke it, or call it through a LET binding or a sheet-scoped or workbook defined name. Qualify a sheet-scoped function with the sheet name to call it from another sheet. Registered functions take precedence. Wrap a parameter name in brackets to declare it optional. The caller can leave trailing optional parameters out or leave individual argument slots empty. XLSX export encodes lexical declarations and references, including optional parameters. An uninvoked callable produces `#CALC!` at cell output. A call that would exceed 16 active LAMBDA bodies returns `#NUM!`. Deeply nested deferred arguments can reach an evaluator resource limit earlier. | [Inline function tests](../tests/eval_lambda.rs) |
| Higher-order arrays | `MAP` spans the tallest and widest input rectangles. It runs the callback at positions shared by every input and fills unmatched positions with `#N/A`. A reported Excel run confirms the spill and errors for perpendicular ranges. Callback execution at unmatched positions still needs Excel verification. `BYROW` and `BYCOL` require one result per row or column. Worksheet ranges supply references to `MAP`, `BYROW`, and `BYCOL` callbacks. `MAKEARRAY` uses one-based row and column indices. Multi-cell callback results produce `#CALC!`. | [Array helper tests](../tests/eval_lambda.rs), [Excel report](https://techcommunity.microsoft.com/discussions/excelgeneral/use-map-function-on-perpendicular-ranges/3886074) |
| Accumulation and omission | `REDUCE` returns the final accumulator. `SCAN` returns one intermediate per input position in row order. Both use the first member when the initial slot is omitted. The callback receives a cell reference for each subsequent member of a worksheet range. A published Excel example shows `SCAN` returning that member before invoking the callback on subsequent members. `ISOMITTED` distinguishes an omitted LAMBDA argument from a passed blank. | [Accumulator tests](../tests/eval_lambda.rs), [Worked Excel example](https://stackoverflow.com/questions/79857888/excel-nested-scan-formula-by-columns) |
| Structured table references | Supports table data by name, qualified columns and adjacent column ranges, and section selectors `#Headers`, `#Data`, `#Totals` and `#All`. `Table[]` selects the same rows as `Table[#Data]`. Insert placeholders are excluded from data. Supports the ordered pairs `#Headers` with `#Data` and `#Data` with `#Totals`. Supports `@` and `#This Row` for the formula’s row, and unqualified selectors inside the enclosing table. `INDIRECT` accepts supported structured references as A1-mode text. | [Table integration tests](../tests/io_worksheet_tables.rs) |
| Three-dimensional references | Supports aggregates such as `SUM(Sheet1:Sheet3!A1)`, `AVERAGE` and `COUNT`. Reversed sheet endpoints stop evaluation. If only the first endpoint is missing, the reference selects the first worksheet; a missing last endpoint stops evaluation. | [Sheet-span tests](https://github.com/yiblet/poirot/blob/master/tests/eval_sheet_spans.rs) |
| Dynamic arrays | Implements `FILTER`, `SORT`, `SORTBY`, `UNIQUE`, `SEQUENCE`, `RANDARRAY`, `HSTACK`, `VSTACK`, `TAKE`, `DROP`, `CHOOSECOLS`, `CHOOSEROWS`, `EXPAND`, `TOCOL`, `TOROW`, `WRAPCOLS`, `WRAPROWS` and `TEXTSPLIT`. | [Array tests](https://github.com/yiblet/poirot/blob/master/tests/eval_internal_array_context.rs) |
| Worksheet spills and `#` references | Tracks spill ranges across edits and removes obsolete spill cells. Formulas and nonblank cells block spills. Multi-cell spills also fail if the output range intersects a worksheet table or merged cells. Competing spills favor the top-left anchor (row, then column); agreement with Excel for that priority is unverified. | [Spill tests](https://github.com/yiblet/poirot/blob/master/tests/dynamic_spills.rs), [spill-reference tests](https://github.com/yiblet/poirot/blob/master/tests/eval_spill_references.rs) |
| Explicit `@` and scalar array results | `@A1:A3` selects the cell in the formula's row. `ArrayResultPolicy::ScalarIntersection` returns a scalar final result while preserving intermediate arrays. | [Array policy](../src/eval/config/array_result_policy.rs) |
| Shared formulas | Imported shared formulas become independent, complete formula strings. Replacing the original anchor does not change its former followers. | [Shared-formula tests](https://github.com/yiblet/poirot/blob/master/tests/shared_formula_lifecycle.rs) |
| Legacy Ctrl+Shift+Enter arrays | XLSX preserves the source, declared rectangle, and saved results. Default calculation clips results to that rectangle and fills unused cells with `#N/A`. `TrustSaved` restores complete saved fixed arrays under `DynamicSpill`. | [File-loss table](#known-incompatibilities) |
| Custom functions | Applications can register functions without replacing builtins. | [Custom functions](../README.md#calculate-the-way-your-application-needs) |
| Excel application features | Excel add-ins, VBA, application automation, PivotTable calculation and what-if data tables are unsupported. | — |

For structured table references, Poirot returns `#NAME?` for an unknown table
and `#REF!` for an unknown column or missing section. Current-row selectors
return `#VALUE!` when the formula's row is outside the selected table's data
rows. An unqualified selector such as `[Amount]` requires a formula cell inside
a table and selects its data column. Scalar operators in table formulas use the
cell from the current row, while range consumers such as `SUM` read the full
column. An explicit `[@Amount]` selects only the current row. Excel's result for a
missing totals section has yet to be verified.

`INDIRECT` resolves structured reference text during evaluation and tracks the
selected range. It recalculates each cycle under the existing volatility policy
and reuses its result for repeated reads within that cycle.

## Compatibility non-goals

- **Iterative circular calculation.** Poirot does not iterate circular formulas
  using Excel's iteration settings. Recursive cell reads can produce `#REF!`,
  and circular spill dependencies can stop evaluation. XLSX imports report a
  `RepresentationLoss` warning when iterative calculation is enabled; its settings
  are not retained on save.
  [Cell execution](../src/eval/session/cells/cell_attempt.rs)
- **External workbook links.** Poirot does not load linked workbooks or
  calculate references to them.
  [Reference failure tests](https://github.com/yiblet/poirot/blob/master/tests/eval_reference_host_contracts.rs)

## Calculation settings

Set spreadsheet behavior with `EvaluationPolicy` and supply time, randomness,
locale and limits through `EvaluationContext`. The [evaluation guide](evaluation.md)
shows how to configure them.

| Setting or input | Effect on results |
| --- | --- |
| Array results | `ArrayResultPolicy::DynamicSpill` is the default. `ScalarIntersection` returns a scalar final result. |
| Saved spill results | `ProducerPolicy::Compute` calculates spill formulas. `TrustSaved` uses their saved results, which can remain stale after input or context changes. |
| Clock and randomness | `as_of_time` fixes the clock; `randomness_seed` controls repeatable draws. Change them when you need fresh values. Excel's recalculation schedule and random sequence are not reproduced. |
| Date system | The workbook selects `Excel1900` or `Excel1904`. Compare date serials using the same system, including Excel's fictitious 1900-02-29 (serial 60). |
| Blanks, empty text and missing arguments | These are distinct inputs and can produce different results. Test direct literals, referenced cells and array members when your model uses them. |
| Numbers | Values use binary64 floating point. Choose tolerances appropriate to your model when comparing numeric results with Excel; compare value types and errors exactly. |
| Calculation mode | Direct and incremental evaluation use the workbook plus scenario edits. An overlay reuses unaffected results; test the sequence of edits your application performs. |
| Limits | Work quotas and parser or execution limits can stop calculation. Parser defaults allow 1,024 expression-parsing steps and nesting depth 128. See [resource configuration](resources.md). |

Worksheet errors such as `#DIV/0!` are `CellValue::Error` results.
Operational errors, such as `EvaluationError::UnsupportedCapability` or exhausted
budgets, stop evaluation and cannot be caught by `IFERROR`.

Unknown functions can yield `#NAME?`, and invalid formula syntax can yield
`#VALUE!` during cell evaluation. Check calculated error values as well as Rust
errors when validating results.

## Internationalization

Use English function names and English month names. Numeric separators, currency
and percent symbols, date order and fixed UTC offset are configured explicitly;
Poirot does not infer the host locale.

| Area | Supported behavior and limits |
| --- | --- |
| Numeric text | `NumberLocale` configures decimal, grouping and time separators, currency and percent symbols. It does not select display formatting. |
| Date/time text | `DateOrder` selects month/day/year or day/month/year for slash dates. Fixed UTC offsets do not model daylight-saving transitions. |
| Sheet and defined names | Exact spellings match. Case-insensitive matching supports ASCII and Latin-1 letter pairs. Other comparisons can be unresolved: checked lookup of `σ` against a sheet named `Σ` returns an error; `sheet_by_name` returns `None`. |
| Text indexing | Ordinary text functions count a surrogate pair as one character, following Excel Compatibility Version 2; `LEN("😀")` is 1. |
| Text storage | Excel UTF-16 text is retained exactly. Language-specific comparison and case conversion still need validation. |
| Number-format display | Format rendering is separate from calculation. Workbook layout and font rendering are unsupported. |

`LENB`, `LEFTB`, `RIGHTB`, `MIDB`, `FINDB`, `SEARCHB` and `REPLACEB` default to
`ByteTextLanguage::NonDbcs`, counting UTF-16 code units: `LENB("😀")` is 2.
Selecting `Dbcs` stops evaluation because Japanese, Chinese and Korean double-byte
indexing is unsupported.

`ASC`, `DBCS` and its `JIS` alias convert Japanese ASCII/kana widths, including
voiced kana. They leave unrelated scripts unchanged and do not implement
Chinese/Korean or Windows code-page conversion.

`BAHTTEXT` produces Thai currency text for magnitudes below 2^53 baht, rounding
to the nearest satang with ties away from zero. It uses เอ็ด for a final one only
after nonzero tens. Agreement with Excel for these wording and rounding rules
remains unverified.

## File support and preservation

Poirot detects XLSX and XLS from file contents. XLSX export creates a fresh
package from supported content. Use `poirot::files::delimited` to select CSV or
TSV explicitly.

| Format | Read | Write | Limits |
| --- | --- | --- | --- |
| XLSX | Yes | Yes | Supports the cell data and styles described below. |
| XLS (BIFF8, Excel 97–2003) | Yes | No | Reads scalar values, supported formula tokens and saved results; styles and number formats are not decoded. |
| XLS (BIFF5/7 or earlier) | No | No | Import refuses the file. |
| Encrypted XLS/XLSX | No | No | No decryption support. |
| CSV and TSV (UTF-8) | Yes | Yes | One sheet of text on import and stored scalar values on export. |
| Native snapshot | Yes | Yes | Poirot-only state; not an Excel interchange format. |

Reading and saving use stored formula results. `Workbook::recalculate()` updates
results throughout a workbook with supported formulas. Calculating selected
outputs leaves other saved results intact.

CSV and TSV import literal fields as text, including numbers, leading zeroes and
formula-like strings. Quoted empty fields become empty text. Unquoted empty
fields leave cells absent, while blank lines retain row presence. The writer
exports one selected sheet and uses the saved result of each formula. Styles,
formulas and workbook metadata are outside the delimited file contract.

XLSX imports and exports preserve cell fonts, pattern fills, four-sided borders,
common alignment and number-format strings, including styled blanks. Theme and
indexed colors retain their source identities and tint; Poirot does not resolve
them to rendered colors.

XLSX import and export preserve table identity, bounds, column captions, and
header and totals row presence. They also retain table style names and display
flags, calculated-column formula definitions, per-column totals functions, labels and
custom formulas, and table AutoFilter controls with value-list, blank, and numeric custom comparison criteria.
Cell formulas are stored separately. Poirot uses supported table filters to infer
why saved rows are hidden. Editing a cell leaves saved row visibility as authored.
Custom table-style
definitions, other filter criteria, sort state, and table extensions are outside
this preservation scope. A worksheet containing tables cannot be duplicated.

An empty or absent internal table name uses its display name. An XLSX save
rejects table display names that match a workbook or sheet-local defined name
under Poirot's identifier comparison policy.
Worksheet-level AutoFilter ranges, controls, value-list, blank, and numeric custom criteria
round-trip separately from table filters. Poirot saves the source rows’ visibility
and does not apply worksheet-level criteria to recalculate which rows are hidden.

XLSX input validation rules retain their ranges, supported comparisons, formulas,
and alert settings. Poirot does not enforce validation while editing cells.
Unsupported validation features are omitted with an import diagnostic.
XLSX formula-based conditional formats retain their ranges, priorities, stop
flags and differential fills. Poirot preserves these rules without rendering or
evaluating them. Unsupported rule types and differential components are omitted
with an import diagnostic.
Sheet renames rewrite supported validation and conditional-format formulas.
Unrelated literal list text is preserved.

Use `Worksheet::grow_table_rows` to append data rows to an imported table. The
edit preserves styled blanks, fills ordinary calculated columns using the first
data row as the formula origin, and extends any filter that reaches the table
bottom or ends immediately before its insert placeholder. Growth requires space
free of cell content, other tables, merged ranges, and saved spills. Totals move
below new data rows. Growth rejects array-style calculated columns and moving
totals formulas containing cell addresses. Address-based references elsewhere
continue to point to their original coordinates. After growth, start a new
evaluation or overlay to read the expanded layout.

Ordinary cell edits leave table bounds as authored. Table header content cannot
be changed independently of the table caption and references; column renaming
is not supported. Header formatting can be changed with `Worksheet::set_style`.

XLSX preserves frozen panes in the primary view, explicit row heights and
column widths, and merged ranges. Use `Worksheet::layout` and
`Worksheet::set_layout` to inspect or edit these sparse records. Merges
preserve file layout and block dynamic arrays from spilling across merged cells.

XLSX import omits unreferenced fonts with unsupported indexed colors and reports
the loss. A cell or named-style format that references such a font produces an
`InvalidIndexedColor` error.

XLSX row and column default styles are retained alongside explicit cell styles.
`Worksheet::effective_style` resolves cell, row and column precedence; use
`Worksheet::set_style` to make an explicit assignment, including General.

Inspect `Workbook::file_metadata.import_warnings` for content that import changed
or omitted. Some losses have no warning; check the table below before relying on
an exported copy.

XLSX saves use Excel's stored spelling for recognized future functions in cell
formulas, defined names and table formulas.
XLSX print areas and print titles are retained as sheet-scoped defined names.

Worksheet and defined-name attributes use SpreadsheetML escaping to preserve
literal escape sequences and whitespace.

Input size quotas default to unlimited. Set import limits with `Workbook::load()`
and `files::ReadOptions` or `files::ResourceBudget`; configure export limits with
`files::WriteOptions`. See [resource configuration](resources.md) for defaults and
failure types.

Native snapshots retain source and calculation state. Source schemas 8, 9 and
12–14 restore with empty worksheet layout. Schema 8 retains its dynamic-array
behavior. Schema 14 retains the table totals settings from earlier exports.
Schemas 17 and 18 restore worksheet filters, merged ranges, and fixed-array geometry.
Schema 19 also retains numeric custom filter comparisons; schema 20 retains worksheet rules.
Schema 21 retains row and column default styles and cell style provenance.
Prepared data from a different source schema or engine revision is discarded, or refused under `RequireCompatible`. See
[restoring native state](evaluation.md#restore-native-state).

### Known incompatibilities

XLS admission errors are wrapped in `IoError::BiffPreflight`; version and XLS
encryption failures have a `BiffRepresentationError` source. Encrypted XLSX uses
`PreflightError::EncryptedXlsx`.

| File content | What Poirot does | What you see |
| --- | --- | --- |
| XLS from Excel 5.0/95 (BIFF5/7) or earlier | Refuses the file. | `BiffRepresentationError::UnsupportedBiffVersion` |
| Encrypted XLS (XOR, RC4 or CryptoAPI), including files encrypted with Excel's default password | Refuses the file; Poirot does not decrypt. | `BiffRepresentationError::EncryptedXls` |
| Password-protected (encrypted) XLSX | Refuses the file; Poirot does not decrypt. | `PreflightError::EncryptedXlsx` |
| Saving as XLS | Legacy XLS is input-only. | No XLS save API |
| XLS worksheet layout | Omits freeze panes, dimensions and merged ranges. | Warning: `XLS charts, macros, drawings, rich styles, ...` |
| XLS styles and number formats | Not decoded; cells import with the default style. | Warning: `XLS raw number formats are not retained; ...` |
| XLS formula tokens Poirot cannot decode, including legacy array formulas entered with Ctrl+Shift+Enter | Keeps the saved value without a formula. | Warning: `Unsupported BIFF formula tokens on sheet N at <cell>` (`N` counts from 0) |
| XLSX legacy array formulas (Ctrl+Shift+Enter) | Preserves the anchor formula, fixed extent and saved results on read and save. | `ScalarIntersection` returns `FixedArrayEvaluation` when it needs a fixed array. |
| XLSX worksheet dimensions | Reads cell coordinates from the required `sheetData` element. The optional `dimension` hint is ignored. | `WorkbookReadError::MissingWorksheetData` when `sheetData` is absent |
| Shared formulas | Resolves each worksheet-local group from its master cell's actual position and imports independent formulas. A present `ref` identifies the master even if its range is empty, stale or malformed. Saves write independent formulas unless you supply shared provenance. | A missing or duplicate master is a read error. Relative references that leave the grid become `#REF!`. |
| XML characters in XLSX exports | Validates cell formulas and defined-name captions and formulas before writing. Cell values retain Excel's UTF-16 escape support. | An invalid XML character in a cell formula or defined name returns `IoError::Unsupported`. |
| Charts, drawings, macros, external links and other unmodeled parts | Omitted. Original XML and unknown attributes are not kept. | Warning: `XLSX charts, macros, drawings, ...` or `XLS charts, macros, drawings, rich styles, ...` |
| Movable split panes and additional worksheet views (XLSX) | Keeps frozen panes from the primary view. | Warning when omitting a pane |
| Column hiding, grouping and best fit (XLSX) | Keeps explicit widths. | Warning when omitting a column setting |
| Gradient fills, diagonal borders and named styles (XLSX) | Omitted or flattened into cell styles. | Warning: `Unsupported XLSX style records omitted ...` |
| Rich text runs | Imported as plain text. | No separate warning |
| Filtered-out rows (`RowVisibility::filtered_out`) | Saves write filtered-out rows as hidden. On XLSX import, hidden table data rows that fail a retained ASCII text or blank selection, or a numeric custom comparison, recover filtered-out status when the saved value proves the failure. Other hidden rows import as manually hidden. | No warning |

## Checking your workbook

1. Check the functions, references and file features your model uses against this
   guide. Keep the original file if you need features that export omits.
2. Capture expected results in Excel for representative inputs and boundary
   cases. Record the Excel version/build, platform, date system, calculation
   settings and locale, and recalculate before capturing results.
3. Load with Poirot, inspect import warnings and calculate the outputs you need.
   Compare value types, errors and array shapes as well as numbers.
4. Repeat the ordered edits your application makes, including changes to branches,
   names and spill ranges. Control time and randomness, and use numeric tolerances
   appropriate to the model.
5. Export, reopen and compare results and required file features. Use `all()` on
   a scenario, or workbook recalculation, when every saved result must be current.

### Run and interpret repository checks

The original model comparison gate can be rerun with
`cargo test --test integration ordinary_workbook::complete_model_comparison_gate -- --exact --nocapture`.
It checks independently calculated values and types, spill extents, formula and
table preservation before and after an input edit and XLSX reopening.

The [compatibility runner](https://github.com/yiblet/poirot/blob/master/crates/poirot-test-runner/README.md)
lists cases, runs a selection and generates reports:

```sh
cargo run -p poirot-test-runner -- list --source json --filter lookup --cases
cargo run -p poirot-test-runner -- run --source json --filter lookup --strict
cargo run -p poirot-test-runner -- run --format json > /tmp/poirot-compat-results.jsonl
cargo run -p poirot-test-runner -- report /tmp/poirot-compat-results.jsonl --html /tmp/poirot-compat-report.html
```

JSON scenarios exercise direct and incremental evaluation. The FODS corpus
compares LibreOffice test fixtures, including cases outside Poirot's supported
features; FODS is not an application workbook input format.

| Outcome | Meaning |
| --- | --- |
| `passed` | The case met its recorded expectation. |
| `mismatch` | The result, type, error or predicate differed from the expectation. |
| `blocked` | A missing capability, unsupported test context or resource limit prevented comparison. |
| `skipped` | The case was not executed. |
| `harness_error` | The test infrastructure could not produce a valid result. |

Normal runs fail on regressions but can succeed with unchanged known mismatches,
blockers or skips. `--strict` fails on those outcomes too; neither mode updates the
baseline. Read case outcomes before interpreting a successful command.

### Compatibility evidence

Use these repository sources to investigate a result:

| Source | What it provides |
| --- | --- |
| [Function catalog](../src/eval/functions/registry/catalog.rs) | Registered names, aliases and argument counts. |
| [Authored scenarios](https://github.com/yiblet/poirot/tree/master/crates/poirot-test-runner/corpus/json) | Expected results, ordered edits, tolerances and evidence for individual cases. |
| [Workbook specifications](https://github.com/yiblet/poirot/blob/master/crates/poirot-test-excel-specs/test-specs/inventory.json) and [source records](https://github.com/yiblet/poirot/blob/master/crates/poirot-test-excel-specs/test-specs/sources.json) | Documented expectations and their sources; specifications may precede implementation. |
| [Runner baseline](https://github.com/yiblet/poirot/blob/master/crates/poirot-test-runner/baseline.json) | Recorded outcomes used to detect regressions. |
| [Comparison evidence](https://github.com/yiblet/poirot/tree/master/crates/poirot-test-runner/evidence) | Observations for the recorded engine, revision and cases. |

Excel observations establish results for the tested inputs and settings.
Apache POI and LibreOffice provide additional comparisons; agreement with them
does not establish agreement with Excel. The cases are not a representative
sample from which to estimate the percentage of compatible workbooks.

Read this guide at the Poirot tag or commit you use. Repository test and evidence
links point to `master`; select the matching revision when comparing results.

## Reporting and maintaining compatibility

[Report an incompatibility](https://github.com/yiblet/poirot/issues) with:

- A minimal formula or workbook and the ordered edits that reproduce it.
- Expected and actual values, types, errors and spill shapes, with evidence for
  the expected result and any numeric tolerance.
- Excel version/build/platform and Poirot tag or commit.
- Evaluation mode, policies, clock/seed, locale, date system and resource limits.
- Import warnings and lost file features, for preservation bugs.

For compatibility fixes, update the relevant behavior or limitation here and add
an independently supported regression test. Changing a known-gap baseline does
not fix the underlying behavior; see [Contributing](../CONTRIBUTING.md).
