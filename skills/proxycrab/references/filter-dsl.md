# Column filter DSL

This reference defines DSL grammar and editor behavior. Combine column conditions and named Lua
filter calls in one expression:

```text
@code(ext'504') & @method(ext'POST') & @uri(reg'^https://.*')
```

For HTTP request/result shapes and read-only versus saved-filter behavior, use
[DSL queries](http-api.md#dsl-with-post-apilogsids) and
[Session filter application](http-api.md#put-apisessions3filter). Save only with explicit user
authorization; use the same HTTP entry point for validation without saving.

For table rows, use the [Session-view helper](http-api.md#session-view-table-helper) with `--dsl`;
for IDs, call the [DSL query API](http-api.md#dsl-with-post-apilogsids) directly. Output column
selection does not restrict which columns the expression can match.

## Grammar and precedence

Top-level atoms are column calls, `#filter-script(...)` calls, or builtin numeric comparisons.
Inside a column call, atoms are string conditions or `error`.
Both levels support grouping, unary `!`, AND (`&` or `&&`) and OR (`|` or `||`).
Precedence is NOT > AND > OR; Rust evaluation short-circuits in source order. Range queries may
first apply the equivalent or necessary [SQL prefilter](#sql-pushdown-and-query-performance).
`&!` means `& !`.
Do not use implicit AND, bare keywords, comments, or nested column calls inside a column call.
Whitespace outside literals is ignored, including newlines. An empty/whitespace-only DSL matches all.

Builtin IDs are `@method`, `@uri`, `@code`, `@source`, `@stage`. Code is a string, with `...` when
there is no response; this is not a column-computation error. Separate numeric builtins are
`@id`, `@created_at`, `@updated_at`, available only through top-level comparisons.
Custom IDs are complete existing column-script paths, not display names, for example
`business/request-id('123')`. They follow the existing Unicode/alphanumeric, dot, hyphen,
underscore and slash path rules. A column need not be displayed to be queried.

| Atom | Meaning |
| --- | --- |
| `'abc'` or `"abc"` | Case-sensitive substring contains |
| `ext'abc'` or `ext"abc"` | Case-sensitive complete string equality |
| `reg'abc'` or `reg"abc"` | Existing Rust fancy-regex syntax; unanchored substring search |
| `error` | This column computation failed |

Prefixes are adjacent to the opening quote. Opposite quotes need no escaping. Backslash escapes
only another backslash or the current closing quote; other sequences stay literal. Thus
`reg'^5\d{2}$'` keeps the regex `\d`, and `'it\'s fine'` contains an apostrophe. Actual newlines
inside strings stay part of the string; `\n` is not decoded by the DSL. Regex itself interprets its
own escapes and supports inline flags, lookaround and backreferences, such as `reg'(?i)^post$'`.

Every regex is compiled before execution, even in an unreachable branch. Invalid syntax/unknown
builtin IDs fail validation. Missing script references fail the query/Session write. Regex runtime
errors, including backtracking-limit errors, make only that regex atom false, not the column erroneous.
Queries are limited to 64 KiB and 64 levels of expression nesting.

## Builtin numeric comparisons

```text
@id > 20 & @uri('example.com')
@created_at <= timestamp'2026-12-01 20:36:11 GMT+08:00'
@updated_at >= 1796128571000
```

Only `@id`, `@created_at`, `@updated_at` support `>`, `>=`, `<`, `<=`, `==`, `!=`.
The RHS is a non-negative decimal integer in the u64 range; no signs, fractions, exponent notation,
quoted numbers or implicit conversions. Comparisons use exact integers, never JavaScript floats.
Time integers are Unix milliseconds. Timestamp literals are allowed only for the two time fields,
using adjacent single/double quotes and exact `YYYY-MM-DD HH:mm:ss GMT±HH:mm` format, with a required
GMT offset (hour 00..23, minute 00..59). Dates are validated and converted to a UTC millisecond
instant once during parsing; instants before the Unix epoch are rejected.

Second-resolution literals mean `.000`, not the entire second. Thus `<= ...20:36:11...` excludes
20:36:11.001 through .999. Use a raw millisecond integer for finer precision; fractional timestamp
formats are not part of this version. Comparisons are complete top-level atoms, so `!@id > 20`
means `!(@id > 20)` and can combine with existing calls using Boolean grouping.

String-column operations and legacy filter options remain unchanged. Numeric builtins do not use
`@id('20')` syntax, and comparisons are unavailable for Code, string columns or custom Lua columns.

## SQL pushdown and query performance

DSL range queries automatically extract bound SQLite predicates; no new API fields or
Session changes are needed. SQL must admit every record that can satisfy the original DSL. Numeric
comparisons on ID/times and complete builtin text-column conditions using exact/contains matching
can be pushed down. Regexes, custom columns and named Lua calls stay in Rust. A column call mixing
supported and unsupported content atoms stays in Rust as a whole.

Code remains a string in the DSL: only its `ext` atoms are translated to integer/NULL parameters.
`@code(ext'504')` matches integer 504; `@code(ext'...')` matches NULL. `ext'0504'`, `ext'+504'` and
nonnumeric literals never match. Code contains/regex matching is not converted to numeric equality.
SQLite `IS` preserves ordinary negation, including NULL; `!@code(ext'504')` includes no-response rows.
Text equality uses binary collation and contains uses `instr`, preserving case, literal `%`/`_`
and embedded NUL characters rather than SQLite's default `LIKE` behavior.

Exact positive AND subtrees are removed from subsequent Rust checks. For example
`@code(ext'504') & #business/check()` checks only Lua after SQL has matched Code. For mixed OR/NOT,
extract only a conservative necessary condition and keep the original subtree in Rust:
`(A & Lua1) | (B & Lua2)` may prefilter with `A | B`, but must not reduce its residual to `Lua1 | Lua2`.
A fully translated expression uses SQL directly and fetches only IDs/outcomes, not decoded captures.
Extraction is bounded to 128 AST nodes (including column-content nodes); larger queries fall back
to the original evaluator, not a validation error. There is no DNF expansion or logical solver.

With read-time redaction, URI predicates stay in Rust; other builtin columns can still be pushed
down because redaction cannot change their values. Header/Body-dependent custom columns and Lua
also remain in Rust and see only redacted input. SQL-rejected rows do not execute per-record
redaction and therefore do not trigger its runtime failures. Redaction compilation is still checked
before SQL scanning when required; candidate-row failures remain fail-closed. Explicit-ID queries
keep the original path. All regexes and script references are still prepared before scanning,
including unreachable branches. Bounds,
`limit` (matching records, not scan work), ordering, persistence and `in_progress_ids` tracking are
unchanged; active nonmatching rows in the original scan range remain tracked. Selective filters
can still scan the database without a useful index. Prefer exact builtin conditions and bounded
ranges before expensive Lua/body work; pure regex queries do not benefit from this optimization.

## Cell context menu

The frontend's Use as filter submenu offers exact match, exact exclusion, and each joined with the
applied filter using AND/OR. Text cells produce `column(ext'value')` or `!column(ext'value')`,
including Code and custom columns whose values look numeric. Only ID/created_at/updated_at use
`>=` / `<=`, labelled ≥ this value / ≤ this value; times use raw row milliseconds, not formatted
second-resolution text. Click applies a DSL filter immediately. Existing column/named-Lua filters
are converted before combination. Add parentheses only when appending AND to a condition with
an OR at query depth zero; appending OR or combining an already grouped condition adds none.
Ignore operators inside quoted strings, regexes, Lua arguments and column-content conditions.
No applied condition means applying only the
new condition. Unsaved editor drafts do not participate. Shared visitors filter locally. The entry
requires the application capability and time operations require loaded raw metadata.

## Structured editor validation

Use the same application entry point for validation and application; its requests, diagnostics,
reference ranges, persistence, and errors are defined by the
[HTTP filter contract](http-api.md#put-apisessions3filter). Session pages use the corresponding
[Backend methods](session-page-backend.d.ts). There are no standalone DSL or regex validation
endpoints. Underline invalid syntax, regexes, and missing references using the returned ranges;
retain the editable source and previous effective filter when application fails. Update local
results only after successful validation/query.

The frontend debounces dryrun by 500 ms and ignores stale replies. Enter cancels a pending timer
and immediately submits non-dryrun, without waiting for an earlier dryrun or requiring a second Enter.
Name completion reuses the
existing column/filter metadata lists; `ext`/`reg`/`error` completion is local to column conditions,
and `timestamp` is offered on the RHS of time comparisons.
Neither strings nor Lua parameter contents are completed. Enter accepts an open completion menu;
Escape closes it without clearing the source. Other editors are unaffected.

## Named Lua filter calls

```text
@code(ext'504') & #business/filter('argument')
#first('a & b') | !#second()
```

Use `#` followed by the full existing filter-script path. The parameter is one single/double-quoted
string using the same DSL escaping; operators inside that string are ordinary argument text.
`#filter()` and `#filter('')` both pass the empty string. Do not use `reg`, `ext`, `error`, multiple
arguments, or a Boolean expression as the parameter. Lua receives the exact string through `...`.

Calls are top-level conditions, never nested inside column conditions. Each reached Rust call
executes in Boolean short-circuit order; SQL prefilters can reject records before any Lua call. Compilation/execution errors and non-Boolean results make the call
false, like existing named Lua filters; `!#broken()` therefore matches. Missing script references
fail query/Session validation, even in an unreachable branch. These are saved-library references,
not inline Lua source. A column and filter may share a path: `business/id(...)` and
`#business/id(...)` address separate libraries.

## Failed columns and ordinary negation

A custom column that fails compilation/execution has no ordinary string value. Contains, exact and
regex atoms return false; `error` returns true. Successful empty/nil column outputs are empty strings,
not errors. NOT always negates the Boolean result, including false caused by a regex runtime error.

```text
business/id(error)                 // find failed column computations
business/id(!'aaa')                // also matches failed computations
business/id(!'aaa' & !error)       // exclude failed computations
business/id('aaa' | error)         // contains aaa, or computation failed
business/id('error')               // ordinary text, not the error atom
```

These explanatory comments are not part of the grammar. `error` does not match failed HTTP requests;
inspect capture `outcome`, `stage` and transport `error` separately.

## Examples

```text
@code(ext'504') & @method(ext'POST') & @uri(reg'^https://.*')
custom_col1('aaa' & 'bbb' &! 'ccc') | !@method(ext'CONNECT')
@uri(reg'^ws://.*' | reg'^wss://.*') | (@method(ext'CONNECT') & @uri('ws'))
```

Column values are computed at most once per record per query. Queries honor the caller's effective
redaction policy, including bodies accessed by custom columns and filter calls. A failed redaction policy fails closed even when
`error` or negation would otherwise match.

Configuration ZIPs include all referenced column and filter scripts. Import conflict renames
rewrite identifiers in the corresponding script library only, never quoted text. Deleting a
referenced column or filter script clears the saved DSL filter.
