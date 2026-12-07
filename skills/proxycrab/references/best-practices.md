# ProxyCrab debugging best practices

For authentication, mutation boundaries, and sensitive-data handling, follow [SKILL.md](../SKILL.md).

## Scope first

Use a dedicated active Session when possible. Record the Session ID in notes and commands so later
active-Session changes cannot silently redirect reads. Remember that direct HTTP routing runs per
request, while a CONNECT result pins one Session for the whole tunnel.

When investigating what the user sees in the log table, start with the
[Session-view table helper](http-api.md#session-view-table-helper). It inherits the saved view
without changing it; use capture detail for evidence beyond the displayed columns.

Start with the cheapest condition that removes the most rows, and remember that only one filter
option can be active at a time:

1. ID or time bounds: `--min-id`/`--max-id`, or DSL `@id`/`@created_at` comparisons;
2. one builtin selector such as `--uri`, `--method`, or `--status`;
3. a DSL expression combining builtin columns, for example
   `--dsl "@code(ext'504') & @method(ext'POST')"`;
4. derived values such as a correlation header, using
   [saved-column DSL](filter-dsl.md#grammar-and-precedence) or an
   [unsaved Lua query](http-api.md#inline-lua-with-post-apilogsids);
5. a named Lua filter `#path('argument')` only when the logic needs more than column values.

Prefer bounded query batches over unbounded parallel fan-out.

## Separate observation from mutation

Inspect at least one unmodified capture before adding an interceptor. When testing an interceptor:

1. read and save the current Session chains;
2. create or update one small interceptor;
3. attach it at a deliberate position;
4. generate new traffic;
5. inspect the new capture's historical execution;
6. compare the request or response with the baseline.

A successful save only proves syntax validation passed. The capture history is the evidence that the
script executed and shows exactly which modifications were recorded. Inspect the historical
changes and runtime failure together, using the
[capture contract](http-api.md#get-apilogsidsession_id3). Lua execution behavior is defined in
[Execution and historical evidence](lua-api.md#execution-and-historical-evidence).

## Diagnose by lifecycle

Distinguish stored capture results from current activity using
[capture detail](http-api.md#get-apilogsidsession_id3) and [ProxyStatus](http-api.md#proxystatus).
A completed transport does not guarantee application success. Classify a failure by where it
happened: connection setup, TLS, body transfer, interceptor execution, or upstream exchange.
The [CaptureError contract](http-api.md#captureerror) defines the exact fields and stage values.

For CONNECT traffic, a successful TLS MITM handshake retains a CONNECT capture and records decrypted
requests as additional captures. Do not mistake the CONNECT row for the application request.
Bypassed CONNECT traffic has no decrypted request detail; inspect the bypass table for source,
authority, reason, outcome, byte counts, and errors.

For TLS or upstream protocol issues, consult the [request-interceptor controls](lua-api.md#request-interceptors).
For complete or snapshot bodies, use the [Body endpoint contract](http-api.md#get-apilogsidbodysession_id3siderequestmax_size16777216).
Asset replacements are identified by their Asset ID in historical modifications.

## Report with traceable evidence

A useful diagnostic report contains:

- Session ID and capture log IDs;
- capture time, method, URI, outcome, and response status;
- proxy failure classification and explanation when present;
- relevant request and response facts;
- interceptor execution order, modifications, and errors;
- the most likely cause and credible alternatives;
- the next discriminating test.

Distinguish direct observations from inference. Avoid dumping the entire capture when a few fields
support the conclusion.

## Preserve evidence

Keep API-returned output intact and check it for credentials and personal data before sharing; see
the [evidence rules](../SKILL.md#safety-and-evidence-rules).
