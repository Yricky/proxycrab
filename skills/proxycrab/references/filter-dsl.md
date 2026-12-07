# Column filter DSL

Use one DSL option for combined column conditions and named Lua filter calls. Standalone Lua
filter options remain supported.

```json
{
  "session_id": 3,
  "filter": {
    "option": {"kind": "dsl"},
    "input": "@code(ext'504') & @method(ext'POST') & @uri(reg'^https://.*')"
  },
  "limit": 100
}
```

Send this to `POST /api/logs/ids`, or `/share-api/logs/ids` with the supplied share token.
Queries are read-only and never combine with or update the Session's saved filter. Save only when
explicitly requested, using `PUT /api/sessions/{id}/filter` with `{filter: <object above>, dryrun:false}`.
Use `filter-apply.mjs --session-id 3 --dsl EXPRESSION` for explicit application, adding `--dryrun`
for validation only. Existing
`column` and named `script` options remain supported. `script_content` remains query-only Lua.

The helper accepts `log-query.mjs --dsl EXPRESSION`; do not combine it with other selectors,
`--input` or `--regex`. The expression itself supplies all column and matching choices.

## Grammar and precedence

Top-level atoms are column calls, `#filter-script(...)` calls, or builtin numeric comparisons.
Inside a column call, atoms are string conditions or `error`.
Both levels support grouping, unary `!`, AND (`&` or `&&`) and OR (`|` or `||`).
Precedence is NOT > AND > OR; evaluation short-circuits in source order. `&!` means `& !`.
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

Use the same application API for validation and application: desktop `apply_filter` with
`{sessionId, request}`, browser/management `PUT /api/sessions/{id}/filter`, or token-protected
`POST /share-api/apply-filter`. The request is `{filter:{option,input}, dryrun}`; dryrun defaults to false. There are no standalone DSL or regex validation endpoints. Both modes return:

```json
{"diagnostics":[],"references":[{"kind":"filter","id":"business/check","start":1,"end":15}],"view":null}
```

`diagnostics` entries contain `message`, `start`, `end`; references contain `kind` (`column` or
`filter`), `id`, `start`, `end`. Ranges are zero-based UTF-16 offsets with an exclusive end, not byte
offsets. ID ranges exclude `#`. Valid input has no diagnostics; syntax/regex and missing-script
errors have ranges for editor underlines. References parsed before a syntax failure are retained.
Validation never executes Lua or scans logs. `dryrun:true` never persists or emits change events.
Non-dryrun saves only after validation passes and returns the saved Session view in `view`.
The sharing entry point never persists and returns `view:null`; the frontend updates its local
filter/results only after successful validation/query. Persistence is chosen by the server entry
point, not a request field. Sharing always uses the token's Session.
Invalid DSL/regexes/missing scripts return diagnostics with `view:null`, keeping previous filters
and results; operational errors use the normal error envelope. ID-query errors stay unchanged.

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

Calls are top-level conditions, never nested inside column conditions. Each reached call executes
in Boolean short-circuit order. Compilation/execution errors and non-Boolean results make the call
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
