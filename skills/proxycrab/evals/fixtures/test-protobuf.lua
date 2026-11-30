-- #display_name: Protobuf 用户名
-- Custom column for raw protobuf responses; read-only, no resource dependencies.
if entry.req.uri.path ~= "/proxycrab-skill-eval/protobuf" then return nil end
if entry.resp == nil then return nil end
local data = entry.resp.body:as_bytes()
if data == nil then return nil end
local message = protobuf.decode(data)
local user_field = protobuf.get(message, 3)
if user_field == nil then return nil end
local user = protobuf.as(user_field, "message")
local name_field = protobuf.get(user, 1)
if name_field == nil then return nil end
return protobuf.as(name_field, "string")
