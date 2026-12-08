-- #display_name: Schema protobuf user
-- Read-only custom column: imports are installed in memory, never fetched from disk.
if entry.req.uri.path ~= "/proxycrab-skill-eval/protobuf" then return nil end
if entry.resp == nil then return nil end
local data = entry.resp.body:as_bytes()
if data == nil then return nil end

local inst = protobuf.instance()
inst:install("reply.proto", [[
package example;
import "common.proto";
message Reply { User user = 3; }
]])
inst:install("common.proto", [[
syntax = "proto3";
package example;
message User { string name = 1; }
]])
local schema = inst:compile()
local value = schema:decode("example.Reply", data)
if value.user == nil then return nil end
-- Local encode/decode verifies the mapping; no Body replacement or saved script writes.
return schema:decode("example.Reply", schema:encode("example.Reply", value)).user.name
