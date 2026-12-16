-- #display_name: 原始Body摘要
-- Temporary read-only column. Empty encoding bypasses HTTP Content-Encoding without changing headers.
if entry.req.uri.path ~= "/proxycrab-skill-eval/encoding" then return nil end
local body = entry.resp.body
if body == nil then return nil end
local raw = body:as_bytes("")
if raw == nil then return nil end
return hex.encode(crypto.digest("sha256", raw))
