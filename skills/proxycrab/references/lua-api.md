# ProxyCrab Lua 5.4 API

This is the authoritative reference for Lua sandbox globals, objects, methods, and execution.
ProxyCrab syntax-checks every saved script and runs it in a fresh sandbox. HTTP payloads and helper
output are defined in [HTTP API](http-api.md), not by the Lua object model below.

## Sandbox and limits

- Lua version: 5.4
- Instruction limit: 100,000 VM instructions
- Sandbox memory limit: 16 MiB, including bytes edits and native range metadata
- Unavailable globals/libraries: `io`, `os`, `package`, `debug`, `dofile`, `loadfile`, `require`
- Script files use the `.lua` suffix.
- Captured bodies and Asset replacements stream without an application-level size limit; Lua string
  replacements and decoded text/JSON body getters remain subject to the 16 MiB limit. File-backed
  bytes views and HTTP byte replacements can exceed it without loading the complete file.

Do not depend on filesystem or process APIs. Upload immutable workspace Assets through the
management HTTP API and resolve them in interceptors with `get_asset(id)`.

## Standard pseudorandom numbers

The Lua 5.4 `math` library remains available in the sandbox, including:

| API | Result |
| --- | --- |
| `math.random()` | Pseudorandom number in `[0, 1)` |
| `math.random(n)` | Integer in `[1, n]` |
| `math.random(m, n)` | Integer in the inclusive range `[m, n]` |
| `math.random(0)` | Integer using all bits of a Lua integer |
| `math.randomseed(x, y?)` | Seed the generator; `y` defaults to zero. Identical seeds reproduce a sequence. With no arguments Lua chooses its seeds. |

These are standard **pseudorandom**, not cryptographic random APIs. Do not use them for passwords,
API keys or security tokens. `os.time` is unavailable because the `os` library is disabled.
For repeatable per-capture values, explicitly seed from capture data:

```lua
math.randomseed(entry.id, 0)
return math.random(1, 1000)
```

The main table shares cached results between duplicate columns referencing the same saved script,
including scripts using `math.random`. Moving/resizing columns does not rerun the script. A missing
cache entry, changed capture or script invalidation can recalculate it, so an unseeded random value
is not guaranteed to remain stable. Direct `logs/views` queries still evaluate their requested
columns separately; inline `script_content` columns remain independent.

## Script display names

All six script kinds (custom columns, filters, routing, request interceptors, response
interceptors, and redaction) support an optional display name in the leading Lua comment header:

```lua
-- #display_name: 鉴权token
```

Only the initial blank lines and single-line `--` comments are scanned. Parsing stops at code
or a Lua long comment (`--[[...]]` / `--[=[...]=]`). Whitespace around the colon and value is
trimmed; the first `#display_name` declaration wins, including an empty declaration. Missing or
empty values fall back to the script's original name. Unknown annotations are ignored.

Display names do not change file names, API paths, `name`, `script_name`, or Session references.
Duplicate labels are allowed. Historical interceptor executions use metadata from their captured
source. Share responses retain the display name without exposing script source.

## Bytes views

The read-only global `bytes` module constructs editable byte views. HTTP Body objects,
Assets returned by `get_asset`, WebSocket current/history messages, and HTTP/WebSocket redaction
Body objects expose `as_bytes()`. It returns a view, **not a Lua string**. Existing
`ws.message.body` and history `.body` properties remain Lua binary strings.

Views share immutable backing memory/files and store edits separately. Nothing writes to a source
file. Repeated `as_bytes()` calls, `sub()` and `clone()` produce independent snapshots: they include
existing edits at creation but do not observe subsequent edits to each other. Ordinary assignment
(`local other = view`) aliases the same editable view.

| API | Behavior |
| --- | --- |
| `bytes.view(binary_string)` | Construct a view over a Lua binary string |
| `bytes.new(size, fill?)` | Create a view filled with a byte; default fill is zero; subject to the memory budget |
| `#view` | Current byte length |
| `view[i]` / `view[i] = byte` | Positive, 1-based byte access; reads outside the view return nil, writes raise an error |
| `view:byte(i?, j?)` | Like `string.byte`: defaults to byte 1, supports negative positions and multiple return values |
| `view:sub(i, j?)` | Like `string.sub`, including negative positions, but returns an independent view |
| `view:find(needle, init?)` | Literal byte search only; accepts a string or view, returns inclusive start/end or nil; no Lua patterns |
| `view:unpack(format, pos?)` | Lua `string.unpack(format, data, pos)` semantics, including alignment and next position; defaults to position 1 |
| `view:set(i, byte)` | Replace one byte with an integer in 0..255 |
| `view:write(i, data)` | Overwrite with a binary string or view without changing length |
| `view:splice(i, delete_count, data)` | Delete then insert bytes; accepts a string or view and can change length; append at `#view + 1` with zero deletions |
| `view:pack(i, format, ...)` | Overwrite with `string.pack(format, ...)` output; does not resize |
| `view:clone()` | Independent snapshot without copying the full content |
| `view:to_string()` | Materialize a Lua binary string, without UTF-8 validation |

Modification positions must be positive integers; out-of-bounds writes, invalid byte values and
memory-limit failures raise errors without partially changing the view. `find` supports the same
initial-position rules as literal Lua string search. `unpack` string fields remain Lua strings.
`tostring(view)` returns a description such as `bytes(128)`, never the payload. Standard Lua
string functions do not accept the userdata directly: use its methods or `to_string()`.

File-backed views may exceed 16 MiB. Length, slices and clones do not read the complete file.
Reads/searches and HTTP submissions use bounded buffers. Lua allocations, edit strings and native
range metadata share the 16 MiB sandbox budget. Large `to_string`, `unpack` string results,
`byte(i,j)` result lists, search needles or edits may exceed that budget and raise errors; slice
first. Edits do not automatically spill to disk. HTTP `as_bytes()` ignores Content-Type and UTF-8,
and decodes gzip/br/deflate/zstd into an immutable temporary file when needed. Reads are lazy but
an interceptor's first original-body getter still waits for the complete capture. Unavailable
bodies return nil; available empty bodies return zero-length views. Storage/decoding failures raise
errors. Assets expose their stored file bytes without automatic content decoding.

Editing a view does not submit it:

```lua
local data = req.body:as_bytes()
if data ~= nil and #data > 0 then
    data[1] = data[1] | 1
    req.body:replace_with_bytes(data)
end
```

`body:replace_with_bytes(data)`, `ws:send(direction, data, type?)`, `base64.encode(data)` and
`base64.url_encode(data, with_padding)` accept binary strings or views. Submissions freeze the
current contents; later edits do not affect them. Base64 decode still returns a binary string.
Existing source permissions remain: filters, custom columns, Assets and WS history cannot write
back. HTTP interceptors use `replace_with_bytes`; WS callbacks use `drop` plus `send`.

HTTP interceptor byte replacement streams into a content-addressed workspace Asset under
`lua-bytes/<sha256>.bin`, reuses identical generated resources, and records the existing
`body_replace_asset` modification and Asset Body source. These resources are visible in the normal
resource list and persist for history/replay; no new Body source type or automatic cleanup is added.
Generated metadata uses `application/octet-stream`; the HTTP Content-Type remains unchanged.
Replacement removes Content-Encoding and forwarding handles the final length as with Asset replacement.
HTTP redaction instead creates a temporary file for the authorized read, without persisting a
workspace Asset. Binary/file-backed redacted snapshot metadata does not retain original inline
content or Asset references; use the authorized snapshot Body endpoint for its bytes. Redaction
getters continue reading originals, including after replacement. WS sends and WS redaction retain
the 16 MiB message limit.

Migration: WS redaction `body:as_bytes()` now returns this editable view. Use
`body:as_bytes():to_string()` when a Lua binary string is required.

## Base64 and JSON globals

Every routing, filter, custom-column, request-interceptor, and response-interceptor sandbox provides
read-only `base64` and `json` modules. Codec inputs and outputs are limited to 16 MiB. Invalid
arguments, malformed input, and limit violations raise Lua runtime errors without returning partial
results.

### Base64

Lua strings are byte strings, so these functions handle arbitrary binary data, including `\0`:

```lua
local standard = base64.encode("hello")       -- "aGVsbG8="
local decoded = base64.decode(standard)       -- "hello"

local padded = base64.url_encode("hello", true)
local unpadded = base64.url_encode("hello", false)
local original = base64.url_decode(unpadded)
```

- `base64.encode(data)` uses the standard alphabet and always writes canonical `=` padding.
- `base64.decode(text)` accepts only the standard alphabet with canonical padding.
- `base64.url_encode(data, with_padding)` uses the URL-safe alphabet and requires the boolean
  padding argument.
- `base64.url_decode(text)` accepts canonical URL-safe text with or without padding.
- Decoders reject whitespace, mixed alphabets, invalid characters, and invalid padding.

### JSON

```lua
local text = json.encode({
  ok = true,
  missing = json.null,
  items = json.array({ "a", "b" }),
})
local value = json.decode(text)
```

`json.encode(value)` and `json.decode(text)` support JSON null, booleans, numbers, UTF-8 strings,
arrays, and objects. `json.encode(nil)` and `json.encode(json.null)` both produce `"null"`. Inside a
table, use `json.null` to retain an object field or array position because assigning Lua `nil`
removes the key.

Unmarked Lua tables map as follows:

- consecutive positive integer keys `1..n` become arrays;
- string-only keys become objects;
- an empty table becomes `{}`;
- sparse arrays, mixed integer/string keys, unsupported key types, cycles, functions, threads, and
  ordinary userdata are rejected;
- shared non-cyclic tables are serialized independently;
- object keys are emitted in lexicographic order.

`json.array(table)` and `json.object(table)` force a container type and distinguish empty `[]` from
`{}`. They mark and return the same table, reject tables that already have metatables, and protect
the marker from replacement. Decoded arrays and objects carry the same protected marker, so empty
containers round-trip. Marked tables still support normal indexing, iteration, and `table.insert`.

JSON input must be valid UTF-8 and contain one complete value followed only by whitespace. Duplicate
object keys use the last value. Signed 64-bit integers stay Lua integers; larger finite numbers
become Lua floating-point numbers and can lose precision. Across all successful `json.decode` calls
in one script execution, ProxyCrab emits at most one `WARN` system log when duplicate keys were
replaced or numbers were converted lossily. It contains script type/name, Capture Log ID when
available, and counts, but no JSON content, field paths, or original values. Failed decodes do not
emit conversion warnings.

JSON nesting is limited to 128 containers. Encoding rejects `NaN` and infinities; decoding rejects
numbers outside the finite `f64` range. Output is compact JSON, not pretty-printed.

Interceptor bodies and persisted capture bodies expose the same decoded JSON representation through
`body:as_json()`.

## Symmetric encryption and Hex

Every Lua sandbox, including routing, filters, custom columns, interceptors, redaction and
WebSocket callbacks, provides read-only `crypto` and `hex` modules. Module fields cannot be
replaced, including with `rawset`.

### Symmetric encryption

`crypto.encrypt(algorithm, options)` and `crypto.decrypt(algorithm, options)` accept the same
options table and return an independent **bytes view**, not a Lua string:

| Algorithm (exact lowercase name) | Key length | IV |
| --- | --- | --- |
| `aes-128-cbc` / `aes-128-ecb` | 16 bytes | CBC requires 16 bytes; ECB rejects a non-nil IV |
| `aes-192-cbc` / `aes-192-ecb` | 24 bytes | Same |
| `aes-256-cbc` / `aes-256-ecb` | 32 bytes | Same |
| `sm4-cbc` / `sm4-ecb` | 16 bytes | Same |

- `options.key` and `options.data` are required; CBC also requires `options.iv`.
  Each accepts a binary Lua string or bytes view, including edited/sliced views.
- `options.padding` is **required** and must be exactly `"pkcs7"`. There is no default and no
  unpadded mode. Encryption always appends padding, including a full 16-byte block for empty or
  block-aligned input. Decryption requires nonempty ciphertext with a length divisible by 16,
  validates padding, and removes it.
- Algorithms are selected by their full names, not inferred from keys. Keys are never truncated,
  padded or derived from passwords. No automatic IV generation, IV prefixing, Hex/Base64 detection,
  salt handling or CryptoJS/OpenSSL `Salted__` envelope support is provided.
- Parameters, malformed ciphertext and invalid padding raise Lua errors, catchable with `pcall`;
  errors never return partial output. Input views are not modified. Result edits do not change inputs.
- This is non-streaming. Inputs/outputs are limited to 16 MiB even for file-backed views. Input,
  temporary native buffers and materialized outputs share the sandbox memory budget, so the usable
  payload can be smaller. Repeated native operations also share the execution work budget.

A temporary custom column can decrypt a raw response without changing captured traffic:

```lua
-- Test key/IV only; replace with the matching raw bytes from your test protocol.
local body = entry.resp.body
if body == nil then return nil end
local ciphertext = body:as_bytes()
if ciphertext == nil then return nil end
local ok, plain = pcall(crypto.decrypt, "aes-128-cbc", {
    key = hex.decode("2b7e151628aed2a6abf7158809cf4f3c"),
    iv = hex.decode("000102030405060708090a0b0c0d0e0f"),
    data = ciphertext,
    padding = "pkcs7",
})
if not ok then return "decrypt failed" end
return hex.encode(plain) -- A scalar even when plaintext is not UTF-8.
```

Use `plain:to_string()` for a binary Lua string, `json.decode(plain:to_string())` for known JSON,
or `base64.encode(plain)` for Base64. A filter must return a boolean; a column must return a scalar
or nil, not the bytes userdata. Encryption uses the same options, with plaintext in `data`;
interceptor submission still requires `body:replace_with_bytes(result)` explicitly.

Raw-byte results interoperate with CryptoJS raw WordArray keys, Java Cipher (AES PKCS5Padding
implementations using PKCS7 block padding), and CommonCrypto AES when mode/key/IV/input bytes match.
SM4 requires a supporting client library/provider. CBC/ECB do not authenticate ciphertext; valid
padding does not prove that the key or message is correct. Do not reuse a CBC IV for new encryption
under the same key, and do not use `math.random` to generate cryptographic keys or IVs.

### Hex

| API | Result |
| --- | --- |
| `hex.encode(data)` | Lowercase Hex string; accepts a binary string or bytes view |
| `hex.decode(text)` | Independent bytes view; accepts a Hex string with uppercase or lowercase digits |

Decode rejects odd lengths, whitespace, `0x` prefixes and non-Hex characters. Both functions accept
empty input. No text encoding conversion is performed. Errors raise without partial output;
input/output caps and shared memory/work budgets apply as above. Hex output is twice the input byte
length, so encoding can exceed the limit even when the input does not.

## Digests and HMAC

Every sandbox provides the following computation-only methods on the read-only `crypto` module:

| API | Result |
| --- | --- |
| `crypto.digest(algorithm, data)` | Independent bytes view containing the message digest |
| `crypto.hmac(algorithm, {key = key, data = data})` | Independent bytes view containing the full HMAC |

Both methods accept only the exact lowercase algorithm names below. HMAC uses the selected digest:

| Algorithm | Digest / full HMAC length | HMAC block size |
| --- | --- | --- |
| `"sha256"` | 32 bytes | 64 bytes |
| `"sha512"` | 64 bytes | 128 bytes |
| `"sm3"` | 32 bytes | 64 bytes |

These methods do not take an IV or require a padding option. Unlike encryption, hashing is one-way and cannot recover the input.

`data` and the required HMAC `key` accept binary Lua strings or bytes views, including edited and
sliced views. Inputs are not modified; later input/result edits do not affect each other. Empty
messages are valid. HMAC accepts arbitrary-length keys, including empty keys: keys longer than the
selected algorithm's block size (64 bytes for SHA-256/SM3, 128 for SHA-512) are hashed first,
and shorter keys use standard internal zero-padding. This is standard HMAC key processing,
not password derivation. Empty keys are supported for interoperability,
not recommended for actual authentication.

```lua
local digest = crypto.digest("sha256", data)
local sha512_digest = crypto.digest("sha512", data)
local sm3_digest = crypto.digest("sm3", data)
local mac = crypto.hmac("sha256", {key = key, data = data})
local sha512_mac = crypto.hmac("sha512", {key = key, data = data})
local sm3_mac = crypto.hmac("sm3", {key = key, data = data})
return hex.encode(mac) -- A scalar column result, not a bytes userdata.
```

Hex/Base64 conversion remains explicit through `hex.encode` / `base64.encode`; `:to_string()`
materializes the raw result bytes. There is no automatic text encoding conversion, JSON
serialization, URL/header normalization, signed-field concatenation or Hex/Base64 input detection.
The complete HMAC is returned: there is no truncation or digest/HMAC verification API.

A temporary column can hash a completed Body with `crypto.digest("sha256", body:as_bytes())` after
checking availability. Existing Body content-decoding rules still apply; the digest covers the bytes
returned by `as_bytes()`, not automatically the original compressed wire representation.
Use `as_bytes("")` to explicitly hash the original compressed Body bytes without changing headers. Local
computation does not change a capture or submit an interceptor replacement.

These are non-streaming functions. Message inputs and HMAC keys each have a 16 MiB cap, including
file-backed views; materialization buffers, inputs and outputs share the sandbox memory budget.
Both key processing and message hashing charge the shared execution work budget. Missing/invalid
arguments, unsupported algorithms and resource failures raise errors catchable with `pcall`, never
partial results. Plain digests provide no keyed authentication; no verification helpers or random
key generation are added.

## Compression and decompression

The read-only global `compression` module is available in every Lua sandbox, independently of
HTTP Bodies, Assets and WebSocket messages.

| API | Behavior |
| --- | --- |
| `compression.compress(data, encoding)` | Compress raw binary data into a new memory-backed Bytes view |
| `compression.decompress(data, encoding)` | Decompress binary data into a new memory-backed Bytes view |

Both arguments are required. `data` accepts a Lua binary string or Bytes view, including edited,
sliced and file-backed views. Results are independent snapshots; neither function modifies its
input, submits a Body replacement, changes headers or persists an Asset.

`encoding` is one string, matched case-insensitively after trimming surrounding whitespace:

| Encoding | Wire format / fixed compression default |
| --- | --- |
| `gzip` | gzip; level 6; decompression merges all concatenated members |
| `deflate` | **zlib-wrapped** deflate; level 6; raw deflate is not accepted |
| `br` | Brotli; quality 5, window 22 |
| `zstd` | Zstandard; level 3; decompression merges all concatenated frames |

No options, configurable levels or dictionaries are exposed. Empty names, `identity`, legacy
UNIX `compress`, unknown names and encoding chains such as `"gzip, br"` are rejected. Brotli
and deflate accept one stream only, not concatenated streams.

Compressing empty data produces a valid compressed stream. Decompressing an empty input raises;
a valid compressed stream with empty decoded content returns an empty Bytes view. Invalid types,
malformed/truncated streams, trailing garbage and resource failures raise Lua errors, catchable
with `pcall`, without returning partial data. Checksums are validated when present in the format;
compression alone is not authentication.

Input is read in bounded blocks with **no fixed input-length cap**, so file-backed inputs can
exceed 16 MiB without materialization. Output remains entirely in memory: its Lua-owned chunks,
native chunk/range metadata and bounded transfer buffers share the sandbox's **16 MiB total
budget** with all other Lua allocations. Native input/output processing also consumes the existing
100,000-instruction work budget; an unrestricted input length does not mean unrestricted work.
`to_string()` materializes an additional binary string and can exceed the budget even when the
Bytes result itself fits. Output does not spill to disk.

When explicitly decompressing an HTTP Body, use `body:as_bytes("")` to obtain its stored payload
without automatic header-based decoding; ordinary `as_bytes()` may already have decoded it.
Existing Body getters and replacement/header rules are unchanged.

```lua
local data = bytes.view(string.char(0, 255, 128) .. "abc")
local encoded = compression.compress(data, "gzip")
local ok, decoded = pcall(compression.decompress, encoded, "gzip")
if not ok then error(decoded) end
assert(decoded:to_string() == data:to_string())
-- No HTTP Body/header or captured data has been changed.
```

## Protobuf without a schema

Every sandbox provides the read-only global `protobuf` module. It decodes raw protobuf message
bytes without a `.proto` file; field names and semantic types are not inferred. The module is
read-only userdata, including against `rawset`, and also provides the schema API below.

| API | Result |
| --- | --- |
| `protobuf.decode(data)` | Ordered, mutable array of `{field, wire, value}` tables; accepts a binary string or bytes view |
| `protobuf.encode(fields)` | Encode an ordered wire array into a bytes view |
| `protobuf.get(message, number, index?)` | Field table for the 1-based occurrence (default 1), or `nil` when absent |
| `protobuf.as(field, type)` | Explicit interpretation: `uint64`, `string`, `bytes`, or `message` |

`decode` preserves duplicate fields and their original order. It parses one complete message;
empty input returns an empty table. Values depend only on the wire type:

| Wire | Lua value |
| --- | --- |
| 0: varint | Unsigned 64-bit decimal string, without loss of precision |
| 1: fixed64 | Unsigned 64-bit decimal string, little-endian interpretation |
| 2: length-delimited | Independent bytes view containing the payload, without tag or length |
| 3: group | Ordered array of child field tables |
| 5: fixed32 | Nonnegative Lua integer, little-endian interpretation |

Wire 4 closes its matching group and is not returned as a separate field. Wire 2 is always bytes,
even if its payload is valid UTF-8 or another valid message. No string/message/packed guessing or
implicit recursion is performed.

`as(field, "uint64")` requires wire 0 and returns a decimal string. `string`, `bytes`, and
`message` require wire 2: `string` strictly validates UTF-8 (including valid control characters),
`bytes` returns a separate editable snapshot, and `message` explicitly decodes the complete payload.
Other scalar interpretations and packed arrays are unavailable in this wire-level API; use a schema
for declared types, field names and packed decoding.
`get` requires integer field numbers in 1..536870911 and positive integer occurrence indices;
it does not merge repeats or apply last-value semantics.

```lua
local message = protobuf.decode(entry.resp.body:as_bytes())
local user_field = protobuf.get(message, 3)
if user_field == nil then return nil end
local user = protobuf.as(user_field, "message")
local name_field = protobuf.get(user, 1)
return name_field and protobuf.as(name_field, "string") or nil
```

Inputs are limited to 16 MiB, including file-backed views. Each decode allows at most 10,000 field
entries across the message and all groups, and at most 64 nested groups. Native parsing and `get`
searches count toward the sandbox execution budget (one unit per visited wire tag/field); UTF-8
conversion charges one unit per started KiB. Lua tables and bytes metadata share the 16 MiB memory
budget, so these are upper bounds rather than guaranteed allocatable sizes. File payloads are
read through bounded windows and retained as ranges instead of being fully materialized.

Errors raise a Lua runtime error; no partial result is returned. Malformed wire-data errors include
a 1-based byte offset relative to the message being decoded. Use `pcall` for expected failures.
Edits to the input or a returned bytes snapshot do not change other snapshots or submit a body
replacement. There is no `body:as_protobuf()`. HTTP `as_bytes()` handles its normal content decoding;
gRPC framing/compression must be handled separately before decoding.

`protobuf.encode(fields)` validates a dense ordered array and encodes wire types 0/1/2/3/5 using
the value representations above. Wire-2 values accept strings or bytes views. Groups contain child
arrays; wire 4 is emitted automatically. Field order and repeats are preserved, but noncanonical
varints are normalized, so byte-for-byte round trips are not promised. Sparse arrays, extra array
keys, invalid values, cycles/depth overflow and oversized outputs raise errors. The result is an
independent bytes view; changing a source view afterwards does not change it. Native validation,
encoding and payload copies share the work/memory budgets; output is limited to 16 MiB.

## Protobuf with schemas

`protobuf.instance()` creates a memory-only collection of proto source files:

```lua
local inst = protobuf.instance()
inst:install("reply.proto", [[
package example;
import "common.proto";
message Reply { User user = 3; }
]])
inst:install("common.proto", [[
syntax = "proto3";
package example;
message User { uint64 id = 1; string name = 2; }
]])
local schema = inst:compile({ add_default = false, enum_type = "name" })
local value = schema:decode("example.Reply", entry.resp.body:as_bytes())
local encoded = schema:encode("example.Reply", value)
-- Only in a response interceptor, when a live Body replacement is intended:
-- resp.body:replace_with_bytes(encoded)
```

| API | Behavior |
| --- | --- |
| `inst:install(filename, text)` | Register UTF-8 source; overwrite the same name. Installation order is irrelevant. |
| `inst:compile(options?)` | Compile every installed file; return an immutable schema snapshot or raise an error. |
| `schema:decode(message_type, data)` | Decode a binary string or bytes view into a mutable field-name table. |
| `schema:encode(message_type, value)` | Encode a field-name table into an independent bytes view. |

Files use relative `.proto` paths (at most 255 bytes), without empty, `.`, `..`, backslash or
control-character segments. Imports resolve exact installed names, including ordinary/public/weak
imports. Missing imports always fail compilation, including `google/protobuf/*.proto` unless
explicitly installed. There is no disk/network access or implicit built-in source. Each file reads
its own proto2/proto3 syntax declaration; an omitted declaration defaults to **proto3**, unlike the
standard compiler default. Later installs/recompilation never modify an existing schema.
Compilation errors include filename and source line/column when available.

Options default to `{add_default=false, enum_type="name"}`; partial options use these defaults.
Only these two keys are accepted. `add_default` must be boolean. `enum_type` must be `name` or
`number`, and controls decode output only. Encoding always accepts enum names or signed 32-bit
integer values. Unknown enum values decode as numbers even in name mode.

| Proto type | Lua representation |
| --- | --- |
| message | Table keyed by exact proto field names, not JSON names |
| repeated | Dense 1-based array, including packed scalar fields |
| map | Table; keys use the scalar mapping below, including decimal strings for 64-bit keys |
| bool / string | Boolean / valid UTF-8 string |
| int32 / sint32 / sfixed32 / uint32 / fixed32 | Range-checked Lua integer |
| int64 / sint64 / sfixed64 / uint64 / fixed64 | Range-checked decimal string, never a floating-point number |
| float / double | Lua number; IEEE NaN/infinities are supported, finite float overflow is rejected |
| bytes | Bytes view on decode; string or bytes view on encode |
| enum | Name or number according to options; unknown values remain numeric |

With `add_default=false`, absent values are omitted. Ordinary proto3 scalars do not preserve
explicit default-value presence; proto2 and proto3 optional fields do. With `add_default=true`,
missing scalars use their proto defaults and repeated/maps become empty tables. Missing message
fields and unselected oneof members are never generated; proto3 optional scalars can receive defaults.
Encoding multiple oneof members, unknown Lua field names, invalid types/ranges, sparse repeated
arrays, cyclic tables or duplicate normalized map keys fails. Missing proto2 required fields fail
encoding, but incomplete messages can be decoded according to `add_default`.

Unknown wire fields, including nested ones, are not exposed or preserved during schema re-encoding.
The schema mapping exposes ordinary fields, not extension-field APIs. Repeated fields, maps,
nested messages and proto2 groups use their declared protobuf encoding. No gRPC framing or
compression inference is performed.

Limits: 64 files per instance, 256 KiB per file, 1 MiB total source, 50,000 lexical tokens per file,
and 64 source nesting levels. Compilation reserves conservative native working/descriptor memory
from the shared 16 MiB sandbox budget; a VM-local cache retains at most four compiled source sets.
Compilation still charges lexical/native work on cache hits. Typed messages have 16 MiB input/output
upper bounds, 64 nesting levels and a 10,000-entry preflight limit including nested tags and packed
items. Unlike raw wire decoding, schema decoding materializes a bounded dynamic message; native
buffers/collections reserve sandbox memory before allocation, and Lua results share the remaining
budget. These upper bounds do not guarantee a given message fits. All failures raise Lua errors
without partial output; use `pcall` when appropriate.

## Routing scripts

A routing script runs once for every direct HTTP request and once at CONNECT for an HTTPS tunnel.
The selected Session stays fixed for the whole tunnel; decrypted requests do not run routing again.
It returns a boolean, `nil`, or a positive Lua integer Session ID.

```lua
if phase == "connect" and req.uri.host == "internal.example.com" then
  return false
end
if source.ip == "127.0.0.1" then
  return true
end
return false
```

- `true` captures into the active Session. If no Session is active, traffic bypasses.
- `false` or `nil` means transparent bypass. HTTPS bypass does not perform TLS decryption.
- A positive Lua integer selects that non-archived Session directly, even if it is inactive or
  no Session is active. Capture and interceptors use the target Session; the active Session is unchanged.
- Nonexistent or archived IDs, zero, negative numbers, floats (including `1.0`), strings, other
  invalid returns, and runtime errors write a system warning and bypass (`routing_script_error`).
- With no selected routing script, the active Session captures all traffic; if no Session is
  active, traffic bypasses.

`get_sessions()` is available only in routing scripts. It returns a 1-based array of all
non-archived Sessions in the current workspace, including inactive Sessions:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | integer | Session ID, usable directly as the script's return value |
| `name` | string | Session name; names can be duplicated |
| `description` | string or nil | Session description |
| `active` | boolean | Whether this is the current active Session |

The list and active flags are a snapshot for this routing execution. Each call returns fresh Lua
tables; local edits do not change Sessions or later calls. An empty workspace returns an empty
array. With no active Session, all active flags are false. No Session write APIs are exposed.

```lua
for _, session in ipairs(get_sessions()) do
  if session.name == "API debugging" and req.uri.host == "api.example.com" then
    return session.id
  end
end
return true -- existing active-Session fallback; bypass when none is active
```

Routing globals are read-only:

| Global/field | Type | Notes |
| --- | --- | --- |
| `phase` | string | `"http"` or `"connect"` |
| `req.method` | string | HTTP method; CONNECT for tunnels |
| `req.version` | string | For example `HTTP/1.1` |
| `req.authority` | string | Request authority or Host |
| `req.uri` | URI object | Includes `raw`, `scheme`, `host`, `port`, `path`, `query` |
| `source.ip` | string | Client IP |
| `source.port` | integer | Client port |
| `source.address` | string | Socket address |

Headers, body, SNI, and ALPN are deliberately unavailable.

## Filter scripts

The filter-bar input is the Lua chunk's first vararg. `entry` is a read-only global. A filter must
explicitly return a boolean.

```lua
local input = ...
if entry.req.uri.host ~= "api.example.com" then
  return false
end
local body = entry.req.body:as_string()
return body ~= nil and body:find(input, 1, true) ~= nil
```

The input is exact, including leading and trailing whitespace. Filter scripts execute even when
the input is an empty string. During normal log filtering,
runtime errors, instruction exhaustion, or non-boolean results count as non-matches without a system
log entry. To run source without saving it, use the [inline Lua query](http-api.md#inline-lua-with-post-apilogsids);
its HTTP contract defines parameters, errors, results, and share support.

Batch filtering may reuse a script's Lua VM and compiled function, but every capture starts with a
fresh sandbox environment, instruction budget, and JSON warning count. Global assignments and
standard-library table changes never carry into the next capture or another script.

Guard `entry.resp` before reading it because in-progress and failed captures might not have one.
Check inexpensive metadata before reading a body because persisted body access performs lazy file
I/O and may decompress up to 16 MiB for every evaluated capture.

## Custom-column scripts

The [batch view API](http-api.md#post-apilogsviews) can run unsaved custom-column Lua in the same
sandbox and effective read-redaction policy. Its HTTP contract defines inline-column requests,
result cells, errors, and share support.

`entry` is the only ProxyCrab-specific global. Return `nil`, string, number, or boolean:

```lua
local body = entry.resp and entry.resp.body:as_json()
return body and body.result or nil
```

`nil` renders as an empty string. Tables, functions, threads, and userdata are rejected.
As with filters, rendering multiple captures may reuse the compiled script, while every capture
receives an isolated sandbox with no global state carried from an earlier row.

## Read-only capture model

### `entry`

| Field | Type | Notes |
| --- | --- | --- |
| `entry.id` | integer | Capture log ID |
| `entry.req` | request | Always present |
| `entry.resp` | response or `nil` | Missing until/unless a response exists |

### Read-only request

| Field | Type |
| --- | --- |
| `entry.req.method` | string |
| `entry.req.version` | string |
| `entry.req.uri` | URI object |
| `entry.req.headers` | read-only headers |
| `entry.req.body` | read-only body |
| `entry.req:get_tag(key)` | string or `nil` |

### Read-only response

| Field | Type |
| --- | --- |
| `entry.resp.status` | integer |
| `entry.resp.version` | string |
| `entry.resp.headers` | read-only headers |
| `entry.resp.body` | read-only body |

### Read-only persisted body

```lua
local request_text = entry.req.body:as_string()
local response_json = entry.resp and entry.resp.body:as_json()
```

- `as_bytes()`, `as_string()` and `as_json()` are available; replacement methods remain interceptor-only.
  Bytes views are locally editable, while the persisted source stays read-only.
- The first getter lazily reads the persisted final Body source recorded on the capture: original
  network bytes, a complete string replacement, or an Asset. Later getters for that capture side
  reuse the default decoded bytes, including across custom columns rendered together; explicit
  encoding overrides are evaluated separately.
- Bodies on `in_progress` captures are unavailable and all getters return `nil`, even if a partial
  capture file exists.
- The text/JSON getters require a textual `Content-Type`. `as_string()` returns `nil` for invalid UTF-8;
  `as_json()` returns `nil` for malformed JSON. Empty text returns `""` / `nil`, respectively.
- gzip, br, deflate, and zstd are decoded first. Invalid encoding declarations raise errors;
  valid declarations with malformed compressed data return `nil` from ordinary text/JSON getters.
  Decoded content over 16 MiB raises a Lua runtime error.
- A storage read failure raises a Lua runtime error. Normal filter evaluation treats it as a
  non-match; custom-column rendering reports a cell error and renders an empty string.

### URI object

| Field | Type | Missing-value behavior |
| --- | --- | --- |
| `raw` | string | Exact URI string |
| `scheme` | string | Empty string |
| `host` | string | Empty string |
| `port` | integer or `nil` | `nil` |
| `path` | string | URI path or original unparsable value |
| `query` | string | Empty string |

Example:

```lua
local uri = entry.req.uri
return uri.scheme .. "://" .. uri.host .. uri.path
```

## Header API

Header names are matched case-insensitively.

Read-only and mutable header objects both provide:

```lua
local first = headers:get("x-name")       -- string or nil
local values = headers:get_all("x-name") -- string array, empty when absent
local all = headers:all()                 -- name -> string array snapshot
```

Mutable request/response headers additionally provide:

```lua
headers:append("x-name", "another-value")
headers:set("x-name", "only-value")
headers:set("x-name", {"first", "second"})
headers:set("x-name", {}) -- delete all values for this name
headers:remove("x-name")
```

- `append` preserves existing values and adds one value.
- `set` replaces existing values for the case-insensitive name with a string or a dense Lua array
  of strings. Array order and duplicate values are preserved; an empty array deletes the header.
  An empty string stores one empty value. Both request and response headers support this form.
- Array elements must be valid UTF-8 strings with valid HTTP header-value syntax; numbers are not
  coerced. Invalid names/values, sparse arrays, and tables with extra keys raise an error before
  changing headers or recording modifications.
- `remove` succeeds even when the header is absent.
- Names and values must be valid HTTP header syntax.
- Every mutation is recorded in the capture's interceptor history.
- A nonempty `set` records `header_set` for the first value and `header_append` for remaining
  values. An empty-array `set` records `header_remove` with the removed values.

## HTTP Body encoding overrides

All HTTP Body readers accept an optional string: `body:as_bytes(encoding?)`,
`body:as_string(encoding?)`, and `body:as_json(encoding?)`. This applies to request/response
interceptors, read-only captures in filters/columns, and HTTP redaction. Asset and WebSocket getters
are unchanged.

- Omitted or `nil`: use the effective Body's `Content-Encoding` header.
- Exact empty string `""`: skip content decoding and read the original bytes of the current Body
  source, including a string or Asset replacement. It also bypasses an invalid encoding header.
- Nonempty string: override the header for this read only. Supported names are `gzip`, `br`,
  `deflate`, `zstd`, and `identity`, case-insensitive with surrounding whitespace trimmed.
  Comma-separated chains are decoded in reverse order; `identity` performs no decoding.
- Unknown names, whitespace-only strings, empty chain items (`"gzip,"`, `",gzip"`) and non-string
  arguments raise Lua errors. Invalid header declarations also raise errors on default reads.
  Invalid values never fall back to raw bytes; only the explicit empty string requests bypass.

```lua
local decoded = resp.body:as_bytes()        -- Header-based content decoding.
local raw = resp.body:as_bytes("")          -- Raw current-source Body bytes, not TLS/HTTP frames.
local json_value = resp.body:as_json("gzip") -- Explicit decoding without changing the header.
local hash = crypto.digest("sha256", raw)  -- Hash compressed bytes when the source is compressed.
```

The argument changes decoding only: `as_string` still requires textual Content-Type and UTF-8,
and `as_json` still parses JSON. Bypass does not make binary data valid text/JSON. Available empty
text returns `""` / nil; unavailable Bodies return nil. Decoding failures for a valid declaration
retain existing behavior: bytes reads raise errors, ordinary text/JSON reads normally return nil,
and strict HTTP redaction reads fail closed, including errors caught inside a policy. Existing
memory/size limits and original-body completion waits still apply.

No header, forwarding data, persisted file or Body replacement is changed by a getter. Default
read-only caches remain separate from explicit overrides, so raw/explicit reads cannot replace a
header-decoded cached result. Interceptor byte caching includes the source and normalized encoding.
HTTP redaction getters still read originals, not staged replacements; explicit reads preserve the
original snapshot and do not implicitly normalize output Content-Encoding. Only an authorized
replacement changes output.

## Request interceptors

A request interceptor receives mutable global `req`:

| Field | Access | Type |
| --- | --- | --- |
| `req.method` | mutable | string |
| `req.version` | read-only | string |
| `req.uri` | mutable | URI object when read; string when assigned |
| `req.headers` | mutable methods | headers |
| `req.body` | mutable methods | body |
| `req:get_tag(key)` | read-only method | string or `nil` |
| `req:set_tag(key, value)` | mutable method | tag |

Example:

```lua
req.method = "BREW"
req.uri = "https://alternate.example.com/new-path?q=1"
req.headers:remove("x-old-debug")
req.headers:set("x-debug-mode", "1")
req:set_tag("debug", "")
req.body:replace_with_string('{"debug":true}')
breakpoint(30000)
```

Method accepts any standard or extension HTTP token. URI accepts any string representable by the
HTTP stack; normal upstream forwarding requires an absolute URI with a host. URI changes do not
automatically rewrite `Host`, allowing scripts to preserve a mismatched Host or update it explicitly.
Version cannot be changed. Tags are string key/value metadata stored with the capture and never sent
upstream. An empty value still counts as present. After the full request chain, presence of
`_crab_skip` skips upstream and produces a default empty HTTP/1.1 200 response before response
interceptors run.

The final request tags also support these proxy-local traffic controls:

| Tag | Unit | Behavior |
| --- | --- | --- |
| `_crab_req_speed` | bytes per second | Pace the final request body sent to the server |
| `_crab_resp_speed` | bytes per second | Pace the final response body sent to the client |
| `_crab_req_timeout` | milliseconds | Bound connection, TLS, paced upload, and response-header wait; default `60000` |
| `_crab_resp_bodyframe_timeout` | milliseconds | Idle timeout before each upstream response-body frame; unset by default |
| `_crab_tls_insecure` | exact string `true` | Disable upstream HTTPS certificate-chain and hostname verification |
| `_crab_upstream_http_version` | `HTTP/1.1` or `HTTP/2` | Force the HTTP version used from ProxyCrab to the upstream server |

The four speed/timeout values must contain only ASCII digits, fit in `u64`, and be greater than zero;
leading zeroes are valid. An invalid final value is ignored and written to the Rust warning log.
Request speed and timeout are resolved after request interceptors; response speed and response-frame timeout are
resolved after response interceptors, including temporary breakpoint scripts. Limits are independent per capture and
direction, count only final outbound body bytes, send no initial or catch-up burst, and do not alter
headers. The response-frame timeout resets after every upstream body frame. It terminates a normal
downstream response on expiry, but only stops and annotates the raw background drain when a response
replacement is already being returned. Tags remain persisted metadata and never become HTTP headers.

`_crab_tls_insecure` is resolved after request interceptors and only the exact final string `true`
enables it. Any other present value is ignored with a Rust warning. It does nothing for HTTP, but it
does apply to HTTPS Upgrade/WebSocket. Insecure and verified HTTPS traffic use separate connection
pools, so later untagged requests cannot reuse an insecure TLS connection. Restrict this tag to a
controlled test host and warn the user that it removes upstream server authentication.

`_crab_upstream_http_version` is resolved after request interceptors and accepts only the exact final
strings `HTTP/1.1` and `HTTP/2`. It controls only the ProxyCrab-to-upstream hop, including
Upgrade/WebSocket, without changing `req.version`, captured client metadata, or request headers.
Forced `HTTP/2` is strict: HTTPS uses H2-only ALPN and cleartext HTTP uses h2c prior knowledge, with
no HTTP/1.1 fallback. Any other present value is ignored with a Rust warning and keeps the default
upstream selection.

The speed/timeout controls exclude bypass, raw CONNECT, Upgrade/WebSocket, and proxy-generated
errors. `_crab_skip` makes request speed/timeout irrelevant, but response speed can
pace a synthetic body created by response interceptors. The upstream-version override applies to
Upgrade/WebSocket but excludes bypass, raw CONNECT, and proxy-generated errors.

## Response interceptors

A response interceptor receives mutable global `resp` plus request global `req`. Request metadata
and headers are read-only; tags remain mutable proxy-local metadata:

| Field | Access | Type |
| --- | --- | --- |
| `resp.status` | mutable | integer from 100 through 999 |
| `resp.version` | read-only | string |
| `resp.headers` | mutable methods | headers |
| `resp.body` | mutable methods | body |
| `req.method` | read-only | string |
| `req.version` | read-only | string |
| `req.uri` | read-only | URI object |
| `req.headers` | read-only methods | headers |
| `req:get_tag(key)` | read-only method | string or `nil` |
| `req:set_tag(key, value)` | mutable method | tag |

Example:

```lua
if req.method == "GET"
  and req.uri.path == "/api/example"
  and req.headers:get("user-agent") ~= nil
then
  resp.status = 777
end
resp.headers:append("x-proxycrab-debug", "1")
local asset = get_asset("fixtures/response.json")
if asset ~= nil then
  resp.headers:set("content-type", asset.content_type)
  resp.body:replace_with_asset(asset)
end
```

Status accepts the full range representable by the HTTP stack, including non-standard codes and
status/body combinations. Values outside 100 through 999 raise a Lua runtime error. Version and
request metadata cannot be changed. `req.body` is not exposed to response interceptors.

## Breakpoints

Saved request and response interceptors provide `breakpoint(timeoutMs)`. Zero returns immediately;
a positive timeout pauses the current network request and behaves like a long-running function call.
The desktop/API can extend the total wait (silently clipped to 1,800 seconds), release it, or run
multiple temporary scripts against the same live phase state. Each temporary execution has the same
phase capabilities except `breakpoint` itself is unavailable, and is persisted as an independent
history record. Lua errors use normal interceptor semantics: mutations before the error remain.
`breakpoint` exists only inside a running saved interceptor; ProxyCrab has no request-arrival pause
independent of an interceptor chain.

## Interceptor body and Asset API

Request and response bodies expose:

```lua
local text = body:as_string()
local value = body:as_json()
body:replace_with_string("new bytes encoded as UTF-8")
local asset = get_asset("fixtures/body.bin")
if asset ~= nil then body:replace_with_asset(asset) end
```

- `as_string()` and `as_json()` read the current effective body: the current script's latest
  replacement, then an earlier interceptor's replacement, otherwise the original inbound body.
- The first original-body read waits until the complete body is downloaded and captured, then the
  outgoing body is replayed from disk. Without a getter call, normal streaming is preserved. An SSE
  or infinite body can block indefinitely unless a response-frame timeout terminates the read.
- Both getters require the current effective `Content-Type` to be textual under ProxyCrab's preview
  rules. `as_string()` returns `nil` for invalid UTF-8. `as_json()` attempts every textual type and
  returns `nil` for malformed JSON. Empty text returns `""` / `nil`, respectively.
- gzip, br, deflate, and zstd are decoded first. Invalid encoding declarations raise errors;
  valid declarations with malformed compressed data return `nil` from ordinary text/JSON getters.
  Decoded content over 16 MiB raises a Lua runtime error.
- Only the last body replacement in one script determines the outgoing body.
- Every replacement call is still recorded in the modification history.
- `replace_with_asset` accepts only an Asset returned by `get_asset`; strings and tables are rejected.
- Asset files are streamed without being loaded into memory and have no application-level size limit.
- Strings remain in Lua-managed memory and are constrained by the sandbox memory budget.
- Replacements remove the current `Content-Encoding` header but do not set `Content-Type`.

`get_asset(id)` is available only in request and response interceptors. Invalid or missing IDs return
`nil`; storage errors raise a runtime error. A returned Asset is read-only and exposes `id`, `size`,
`content_type`, `sha256`, and `created_at`, plus `as_bytes()` for an editable view. Assets are immutable and shared by the whole workspace.
IDs allow `[a-z0-9_./-]`, up to 255 bytes total and 100 bytes per segment. They cannot begin/end with
`/`, contain `//`, or use `.`, `..`, or `.metadata` as a segment.

Request interceptors execute after request headers arrive; response interceptors execute after
response headers arrive. Raw bodies stream to capture storage while the normal or replacement body
is transferred. A getter that consumes the raw body switches the normal path to disk replay after
interceptor execution.

## Execution and historical evidence

At the beginning of a routed request, ProxyCrab pins the selected Session and snapshots the exact source of
every enabled, present request and response interceptor. Response interceptors use the same
snapshot even if the files or Session chain change while the request is in flight.

Historical execution records preserve the source and modifications needed to verify what ran.
For their fields, source retrieval, and entry-snapshot availability, use the
[capture detail contract](http-api.md#get-apilogsidsession_id3).

Disabled and missing scripts do not execute and are not recorded.

Mutations performed before a runtime error remain applied. Traffic continues when possible: the
remaining interceptors in the chain still execute, the
error is stored on the capture, and an entry is written to the system log. Inspect the historical
modifications and runtime failure together; an error does not imply “no effect.”

## Patterns

### Compound filter with nil safety

```lua
local host = ...
if entry.resp == nil then
  return false
end
return entry.req.uri.host == host and entry.resp.status >= 500
```

### Correlation-ID custom column

```lua
return entry.req.headers:get("x-request-id")
    or entry.req.headers:get("x-trace-id")
```

### Add a request debug header

```lua
req.headers:set("x-debug-mode", "1")
```

### Remove response caching

```lua
resp.headers:remove("cache-control")
resp.headers:remove("expires")
resp.headers:set("cache-control", "no-store")
```

### Replace a JSON response

```lua
resp.headers:set("content-type", "application/json; charset=utf-8")
resp.body:replace_with_string('{"ok":true,"source":"proxycrab"}')
```

When changing body format, update relevant metadata such as `content-type`. The HTTP stack may
reconcile transfer framing, but scripts should not rely on stale semantic headers.

## Read-time redaction scripts

Redaction is a read policy bound to a local management identity, ordinary API key, or Session share. Without a startup `--redaction-script` policy, an unbound identity receives original
data. A startup policy overrides all identity/share bindings, including UIKey; see
[redaction policy precedence](http-api.md#redaction-library-and-bindings). A missing/broken effective script causes
`redaction_failed`; there is no fallback to original content. Forwarding, live interceptor execution,
and persisted captures never run redaction. Interceptor modification history and executed source are
outside this policy; historical snapshots and their bodies are redacted independently.

The globals are `req`, `resp` (nil when absent), and `context`:

```lua
-- #display_name: Hide credentials
if context.req.header == "loaded" and req and req.headers then
  req.headers:remove("authorization")
  req.headers:remove("cookie")
end
if resp and context.resp.header == "loaded" then
  resp.headers:remove("set-cookie")
end
if resp and context.resp.body == "loaded" then
  local value = resp.body:as_json()
  if value then
    value.token = "[redacted]"
    resp.body:replace_with_string(json.encode(value))
  end
end
```

`context.api` is the route template (for example `/api/logs/{id}` or `/share-api/logs/views`), without IDs or query tokens. `context.req.header`, `context.req.body`,
`context.resp.header`, and `context.resp.body` each contain `unloaded`, `loaded`, or `redacted`.
Header state includes request URI and message metadata. Body availability implies header
availability. Unloaded fields are nil. URI built-in filtering and URI-only summaries provide only
`req.uri`; `req.headers`, `req.body`, `req.method`, and `resp` are nil. Other built-in filters and
empty filters do not execute redaction. Custom-column filters and filter scripts operate on the
redacted input, with bodies loaded only when accessed.
DSL range queries may prefilter immutable builtin columns in SQL before per-record redaction; URI
conditions are never pushed down under a redaction policy. SQL-rejected records do not execute
redaction or trigger its runtime errors. Required policy preparation/compilation still precedes
scanning, and failures on candidate records remain fail-closed. Explicit-ID reads are unchanged.

HTTP redaction flows whose capture outcome is `in_progress` never load either body: both body
states remain `unloaded` and `req.body` / `resp.body` are nil. URI and header redaction still runs.
Redacted details return empty bodies, and standalone Body reads report body unavailable using
the existing endpoint error. This also applies to snapshot/breakpoint reads for in-progress captures.
A later read after completion resumes normal body loading/redaction; completed or failed captures
retain ordinary decoding and policy failures. This guard does not expose `outcome` to Lua or add
per-side completeness tracking, and does not change complete WebSocket message redaction.

Within a redactor, getters always return the original value for this record/snapshot, including
reads after writes and reads of already-redacted parts. Only parts `loaded` at invocation start
accept writes. Header `get/get_all/all/set/append/remove`, request `uri` assignment, and Body
`as_bytes/as_string/as_json/replace_with_bytes/replace_with_string` are supported. Method, status and HTTP version are read-only.
Successful completion (including early return/no edits) marks every loaded part redacted and commits
all writes. Failure commits none and refuses output. Header decisions that depend on a later body
cannot be deferred by early return. Body replacement normalizes output encoding/length metadata;
original encoding metadata is retained privately for decoding original bytes. A successfully read
original text Body is cached for the flow and reused by later stages and output, so subsequent file
appends cannot change the data already examined by the script. Text body decoding
errors and size-limit errors fail the read. Binary `as_string/as_json` returns nil; replacing the
body with a string is supported without reading its original bytes.

Each API request compiles its selected script once and isolates globals between records/stages.
States and output are scoped to a record/snapshot in that request. Each request resolves its
own policy version; failed reads must not fall back to original data.
No cross-request or cross-snapshot result cache is used.

## WebSocket interception callbacks

A connection request interceptor can register **one** callback with `req:on_ws_message(function(ws) ... end)`.
Registration is unavailable in temporary breakpoint scripts; attempts raise a Lua error.
The runtime retains the Lua closure and its captured variables for the upgraded connection. Only
successful HTTP/1.1 WebSocket upgrades activate callbacks. Editing a library script affects new
connections, not the closures or source snapshots of existing ones.

```lua
local received = 0
req:on_ws_message(function(ws)
    received = received + 1
    local message = ws.message
    if message.direction == "request" and message.type == "text" and message.body == "ping" then
        ws:drop()
        ws:send("response", "pong", "text")
    end
end)
```

| API | Behavior |
| --- | --- |
| `ws.message` | Read-only current complete message. `body` is a Lua byte string; `direction`/`side` is `request` (to server) or `response` (to client); `type` is `text` or `binary`. Metadata includes IDs and provenance described in the HTTP reference. |
| `ws:drop()` | Stops this message before later callbacks/delivery; still records it with `status=dropped`. Does not return from the Lua function or cancel its sends. |
| `ws:send(direction, body, type?)` | Stages a new message for either direction. `type` defaults to `text`; text must be valid UTF-8, binary accepts arbitrary bytes. Payload limit is 16 MiB. |
| `ws:history(after_sequence?, limit?)` | Read-only page of finalized messages from both directions, including generated, dropped and failed messages. Defaults: after sequence 0, limit 64; limit is clamped to 1–256. Access `#page` and `page[i]`; advance using the last item's `sequence`. History excludes the current message and queued messages. |

Current messages, history entries, and nested provenance metadata are read-only. To replace a
message, call `drop()` and `send()` to the same direction. During callbacks `req` and its previously
captured headers/body aliases are read-only; request mutations, new registration and request
breakpoints are unavailable. Captured local variables remain mutable. `ws:drop`, `ws:send` and
`ws:history` are scoped to the active invocation; retaining an old `ws` does not permit later writes.

Callbacks run serially per connection in request-interceptor registration order. Each original
network message completes its entire derived chain before the next original message starts.
Original messages proceed through the chain before their sends. Successful sends append to one
FIFO queue in call order. A generated message starts at the callback **after its sender**, even if
its direction differs; it never invokes the sender or earlier callbacks. For example, A processing
M emits X1/X2, then B processing M emits Y: the order is M, X1, X2, Y. If X1 emits Z, Z goes behind Y.
Ping, Pong and Close are handled by the protocol layer and do not invoke Lua callbacks.

A callback's sends/drop commit together only when it succeeds. Errors or instruction-budget
exhaustion cancel those effects, record an invocation error and pass the unchanged message to the
next callback. The callback is invoked again for subsequent messages. Lua variable changes are not
rolled back. The pending FIFO limit is **16384 messages**, counting the invocation's staged sends,
excluding history and the message currently processing. Overflow fails the invocation even if
its Lua error is caught, cancelling all of that invocation's staged sends/drop; previously committed
queue entries continue processing.

Calling `on_ws_message` twice in one request script raises a Lua error. If caught with `pcall`, the
first registration remains; otherwise request-script failure cancels its registration. Any other
uncaught request-script error likewise cancels registration.

For final-message provenance, failures, and historical source lookup, use the
[WebSocket message contract](http-api.md#websocket-message-capture), not the current script library.
Compression (`permessage-deflate`) is supported; callbacks see decoded, reassembled payloads.

## WebSocket read-time redaction

A bound script must explicitly opt in using an exact standalone comment:

```lua
-- @proxycrab websocket-messages
if context.kind == "websocket_message" then
    local current = req or resp
    -- req exists only for C2S; resp exists only for S2C.
    if context.type == "text" then
        local value = current.body:as_json()
        value.access_token = nil
        current.body:replace_with_json(value)
    else
        current.body:hide()
    end
end
```

The message invocation provides read-only `context`: kind, api, session_id, log_id, id, type,
started_at, completed_at, size, content_available, omitted_reason. `req`/`resp` offers read-only
connection `uri` (the usual URI view), `version` (`WebSocket/13`), and current-message `body`.
No top-level `message` object, HTTP headers/method/status, or raw container is exposed.
Message body methods: `as_string()` (UTF-8), `as_bytes()` (editable bytes view), `as_json()`,
`replace_with_string(value)`, `replace_with_bytes(value)`, `replace_with_json(value)`, `hide()`.
Reads observe original message bytes; replacements stage output and do not modify capture/forwarding.
`hide()` differs from replacing with an empty string. Size limits and script failures are fail-closed.

The opt-in applies only to message invocations; scripts must still handle ordinary HTTP reads.
Legacy bound scripts cannot read WS content until opted in. Metadata indexes expose no payload and
remain available: original timing, direction, type and byte size are intentionally not anonymized.
Identity/share bindings and process-forced policies use the existing precedence. No binding means
original content according to ordinary read permission. URI/handshake redaction remains the existing
HTTP flow. Under policies, close reasons are suppressed rather than exposed outside message redaction.


## Asset best practices for configuration sharing

Keep resources used by a script together under one asset directory. Document the asset IDs or directory prefixes in comments at the top of the Lua script, for example:

```lua
-- 随附资源：
-- mock/login/
-- certs/demo.pem
```

When enabling Session configuration sharing, manually select those asset IDs or slash-terminated prefixes. Prefixes include all nested assets and later additions at download time. Comments are documentation for the author; the sharing feature does not parse Lua code or comments to discover dependencies.

Ordinary asset uploads never overwrite existing IDs. Bundle import can replace an existing asset only after the receiver explicitly chooses overwrite for that conflict.
