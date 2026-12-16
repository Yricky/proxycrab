-- #display_name: 显式解压Body
-- Temporary read-only column: avoid automatic decoding before explicit decompression.
if entry.req.uri.path ~= "/proxycrab-skill-eval/compression" then return nil end
local body = entry.resp.body
if body == nil then return nil end
local raw = body:as_bytes("")
if raw == nil then return nil end
local ok, decoded = pcall(compression.decompress, raw, "gzip")
if not ok then error(decoded) end
return hex.encode(decoded)
