-- #display_name: SHA256摘要
-- Temporary read-only column; hash the complete raw response bytes without changing traffic.
if entry.req.uri.path ~= "/proxycrab-skill-eval/digest" then return nil end
local body = entry.resp.body
if body == nil then return nil end
local data = body:as_bytes()
if data == nil then return nil end
return hex.encode(crypto.digest("sha256", data))
