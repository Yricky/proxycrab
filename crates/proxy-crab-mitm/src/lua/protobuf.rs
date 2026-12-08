//! Wire tables and compiled schema APIs. Length-delimited wire values stay bytes until interpreted.
use mlua::{Error as LuaError, IntoLua, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};

use super::{INSTRUCTION_LIMIT, InstructionCounter, MEMORY_LIMIT, bytes::BytesView};

mod schema;
#[cfg(test)]
mod schema_tests;
mod wire;

const FIELD_LIMIT: usize = 10_000;
const GROUP_DEPTH_LIMIT: usize = 64;
const MAX_FIELD: i64 = (1 << 29) - 1;

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let module = lua.create_table()?;
    module.set("decode", lua.create_function(decode)?)?;
    module.set("encode", lua.create_function(wire::encode)?)?;
    module.set(
        "get",
        lua.create_function(
            |lua, (message, number, index): (Table, Value, Option<Value>)| {
                let number = positive_integer(number, MAX_FIELD, "field number")?;
                let index = positive_integer(
                    index.unwrap_or(Value::Integer(1)),
                    i64::MAX,
                    "occurrence index",
                )?;
                let len = message.raw_len();
                if len > FIELD_LIMIT {
                    return Err(LuaError::runtime("protobuf field count exceeds 10000"));
                }
                let mut occurrence = 0;
                for i in 1..=len {
                    charge(lua, 1)?;
                    let field: Table = message.raw_get(i)?;
                    if field.raw_get::<Value>("field")? == Value::Integer(number) {
                        occurrence += 1;
                        if occurrence == index {
                            return Ok(Some(field));
                        }
                    }
                }
                Ok(None)
            },
        )?,
    )?;
    module.set("as", lua.create_function(interpret)?)?;
    module.set(
        "instance",
        lua.create_function(|_, ()| Ok(schema::Instance::default()))?,
    )?;
    lua.globals().set("protobuf", ProtobufModule(module))
}

// Userdata prevents rawset from shadowing functions shared by reusable row environments.
struct ProtobufModule(Table);
impl UserData for ProtobufModule {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |_, this, key: Value| {
            this.0.raw_get::<Value>(key)
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |_, _, (_key, _value): (Value, Value)| {
                Err::<(), _>(LuaError::runtime(
                    "attempt to modify read-only protobuf module",
                ))
            },
        );
    }
}

fn positive_integer(value: Value, max: i64, label: &str) -> mlua::Result<i64> {
    match value {
        Value::Integer(n) if n > 0 && n <= max => Ok(n),
        _ => Err(LuaError::runtime(format!(
            "protobuf {label} must be an integer in 1..{max}"
        ))),
    }
}

// Native scans share the execution counter, including repeated calls and get() searches.
fn charge(lua: &Lua, units: u32) -> mlua::Result<()> {
    if lua
        .app_data_ref::<InstructionCounter>()
        .expect("instruction counter")
        .add(units)
        > INSTRUCTION_LIMIT
    {
        return Err(LuaError::runtime("protobuf work limit exceeded"));
    }
    Ok(())
}

fn interpret(lua: &Lua, (field, kind): (Table, Value)) -> mlua::Result<Value> {
    let Value::String(kind) = kind else {
        return Err(LuaError::runtime("protobuf type must be a string"));
    };
    let kind = kind.to_str()?;
    let wire = match kind.as_ref() {
        "uint64" => 0,
        "string" | "bytes" | "message" => 2,
        _ => {
            return Err(LuaError::runtime(
                "protobuf type must be uint64, string, bytes or message",
            ));
        }
    };
    if field.raw_get::<Value>("wire")? != Value::Integer(wire) {
        return Err(LuaError::runtime(format!(
            "protobuf {kind} requires wire type {wire}"
        )));
    }
    let value: Value = field.raw_get("value")?;
    if kind == "uint64" {
        let Value::String(text) = value else {
            return Err(LuaError::runtime(
                "protobuf uint64 value must be a decimal string",
            ));
        };
        let parsed = if text.as_bytes().len() <= 20 {
            text.to_str()?.parse::<u64>().ok()
        } else {
            None
        };
        let number = parsed.ok_or_else(|| LuaError::runtime("invalid protobuf uint64 value"))?;
        return Ok(Value::String(lua.create_string(number.to_string())?));
    }
    let bytes = BytesView::input(lua, value)?;
    if bytes.len > MEMORY_LIMIT {
        return Err(LuaError::runtime("protobuf input exceeds the 16 MiB limit"));
    }
    match kind.as_ref() {
        "bytes" => bytes.into_lua(lua),
        "message" => decode(lua, bytes.into_lua(lua)?),
        "string" => {
            charge(lua, bytes.len.div_ceil(1024) as u32)?;
            let text = bytes.to_string(lua)?;
            text.to_str()
                .map_err(|_| LuaError::runtime("protobuf string must be valid UTF-8"))?;
            Ok(Value::String(text))
        }
        _ => unreachable!(),
    }
}

fn decode(lua: &Lua, data: Value) -> mlua::Result<Value> {
    let input = BytesView::input(lua, data)?;
    if input.len > MEMORY_LIMIT {
        return Err(LuaError::runtime("protobuf input exceeds the 16 MiB limit"));
    }
    let mut cursor = Cursor {
        input,
        pos: 0,
        fields: 0,
        window: [0; 4096],
        window_start: 0,
        window_len: 0,
    };
    cursor.message(lua, 0, None)?.into_lua(lua)
}

struct Cursor {
    input: BytesView,
    pos: usize,
    fields: usize,
    window: [u8; 4096],
    window_start: usize,
    window_len: usize,
}

impl Cursor {
    fn error(&self, reason: &str) -> LuaError {
        LuaError::runtime(format!(
            "invalid protobuf at byte {}: {reason}",
            self.pos + 1
        ))
    }

    fn read<const N: usize>(&mut self) -> mlua::Result<[u8; N]> {
        if N > self.input.len - self.pos {
            return Err(self.error("truncated value"));
        }
        let mut result = [0; N];
        for byte in &mut result {
            if self.pos < self.window_start || self.pos >= self.window_start + self.window_len {
                self.window_start = self.pos;
                self.window_len = self.window.len().min(self.input.len - self.pos);
                self.input
                    .read(self.pos, &mut self.window[..self.window_len])?;
            }
            *byte = self.window[self.pos - self.window_start];
            self.pos += 1;
        }
        Ok(result)
    }

    fn varint(&mut self) -> mlua::Result<u64> {
        let mut value = 0;
        for i in 0..10 {
            let byte = self.read::<1>()?[0];
            if i == 9 && byte > 1 {
                return Err(self.error("varint exceeds uint64"));
            }
            value |= u64::from(byte & 0x7f) << (7 * i);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(self.error("varint exceeds 10 bytes"))
    }

    fn message(&mut self, lua: &Lua, depth: usize, end_group: Option<u64>) -> mlua::Result<Table> {
        let result = lua.create_table()?;
        let mut index = 0;
        while self.pos < self.input.len {
            charge(lua, 1)?;
            let tag = self.varint()?;
            let number = tag >> 3;
            let wire = tag & 7;
            if number == 0 || number > MAX_FIELD as u64 {
                return Err(self.error("field number must be in 1..536870911"));
            }
            if wire == 4 {
                if end_group != Some(number) {
                    return Err(self.error("unmatched end-group"));
                }
                return Ok(result);
            }
            self.fields += 1;
            if self.fields > FIELD_LIMIT {
                return Err(self.error("field count exceeds 10000"));
            }
            let value = match wire {
                0 => lua
                    .create_string(self.varint()?.to_string())?
                    .into_lua(lua)?,
                1 => lua
                    .create_string(u64::from_le_bytes(self.read()?).to_string())?
                    .into_lua(lua)?,
                2 => {
                    let len = self.varint()?;
                    if len > (self.input.len - self.pos) as u64 {
                        return Err(self.error("truncated length-delimited payload"));
                    }
                    let start = self.pos;
                    self.pos += len as usize;
                    self.input.slice(lua, start, self.pos)?.into_lua(lua)?
                }
                3 => {
                    if depth >= GROUP_DEPTH_LIMIT {
                        return Err(self.error("group depth exceeds 64"));
                    }
                    self.message(lua, depth + 1, Some(number))?.into_lua(lua)?
                }
                5 => Value::Integer(i64::from(u32::from_le_bytes(self.read()?))),
                _ => return Err(self.error("unsupported wire type")),
            };
            let field = lua.create_table_with_capacity(0, 3)?;
            field.raw_set("field", number)?;
            field.raw_set("wire", wire)?;
            field.raw_set("value", value)?;
            index += 1;
            result.raw_set(index, field)?;
        }
        if end_group.is_some() {
            return Err(self.error("missing end-group"));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{bytes::Source, safe_lua};
    use std::io::Write;

    fn run(source: &str) {
        let (lua, _) = safe_lua().unwrap();
        lua.load(source).exec().unwrap();
    }

    #[test]
    fn protobuf_preserves_wire_values_order_repeats_and_explicit_types() {
        run(r#"
            local raw = string.char(8, 150, 1, 18, 5) .. 'hello'
                .. string.char(8, 200, 1, 25) .. string.rep(string.char(255), 8)
                .. string.char(37) .. string.rep(string.char(255), 4)
                .. string.char(43, 8, 1, 44, 50, 2, 8, 7, 58, 0)
            local m = protobuf.decode(raw)
            assert(#m == 8 and m[1].field == 1 and m[1].wire == 0)
            assert(m[1].value == '150' and m[3].value == '200')
            assert(protobuf.get(m, 1) == m[1] and protobuf.get(m, 1, 2) == m[3])
            assert(protobuf.get(m, 1, 3) == nil and protobuf.get(m, 99) == nil)
            assert(protobuf.as(m[1], 'uint64') == '150')
            assert(m[4].wire == 1 and m[4].value == '18446744073709551615')
            assert(m[5].wire == 5 and m[5].value == 4294967295)
            assert(m[6].wire == 3 and m[6].value[1].value == '1')
            assert(protobuf.as(m[2], 'string') == 'hello')
            assert(type(m[7].value) == 'userdata')
            local child = protobuf.as(m[7], 'message')
            assert(protobuf.as(protobuf.get(child, 1), 'uint64') == '7')
            assert(#protobuf.as(m[8], 'message') == 0)
            assert(protobuf.as(m[8], 'string') == '')
            assert(#protobuf.decode('') == 0)
            assert(protobuf.decode(string.char(248,255,255,255,15,0))[1].field == 536870911)
            local max = protobuf.decode(string.char(8) .. string.rep(string.char(255), 9) .. string.char(1))
            assert(protobuf.as(max[1], 'uint64') == '18446744073709551615')
            local fixed = protobuf.decode(string.char(9,8,7,6,5,4,3,2,1,21,4,3,2,1))
            assert(fixed[1].value == '72623859790382856' and fixed[2].value == 16909060)
            -- Valid wire data remains bytes even if it is also valid UTF-8.
            assert(protobuf.as(m[7], 'string') == string.char(8, 7))
        "#);
    }

    #[test]
    fn protobuf_wire_encoder_round_trips_and_validates_inputs() {
        run(r#"
            local raw = string.char(8, 150, 1, 18, 3) .. 'abc'
                .. string.char(8, 1, 25) .. string.rep(string.char(255), 8)
                .. string.char(37) .. string.rep(string.char(255), 4)
                .. string.char(43, 8, 1, 44)
            local fields = protobuf.decode(raw)
            assert(protobuf.encode(fields):to_string() == raw)
            fields[2].value = bytes.view('xyz')
            local encoded = protobuf.encode(fields)
            fields[2].value[1] = 0
            assert(protobuf.as(protobuf.decode(encoded)[2], 'string') == 'xyz')
            assert(#protobuf.encode({}) == 0)
            assert(protobuf.encode(protobuf.decode(string.char(8, 128, 0))):to_string() == string.char(8, 0))
            for _, bad in ipairs({
                {[2] = fields[1]}, {fields[1], extra = true},
                {{field=0, wire=0, value='0'}}, {{field=1, wire=4, value='0'}},
                {{field=1, wire=0, value='18446744073709551616'}},
                {{field=1, wire=5, value=4294967296}}, {{field=1, wire=2, value={}}},
            }) do assert(not pcall(protobuf.encode, bad)) end
            local cycle = {}; cycle[1] = {field=1, wire=3, value=cycle}
            assert(not pcall(protobuf.encode, cycle))
        "#);
    }

    #[test]
    fn protobuf_wire_encoder_obeys_limits() {
        let (lua, _) = safe_lua().unwrap();
        let error = lua
            .load(
                r#"
            local fields = {}
            for i = 1, 10001 do fields[i] = {field=1, wire=0, value='0'} end
            return protobuf.encode(fields)
        "#,
            )
            .eval::<mlua::Value>()
            .unwrap_err();
        assert!(error.to_string().contains("field count"), "{error}");
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(16 * 1024 * 1024).unwrap();
        let (lua, _) = safe_lua().unwrap();
        lua.globals()
            .set(
                "large",
                Source::file(file.path()).unwrap().view(&lua).unwrap(),
            )
            .unwrap();
        let error = lua
            .load("return protobuf.encode({{field=1, wire=2, value=large}})")
            .eval::<mlua::Value>()
            .unwrap_err();
        assert!(error.to_string().contains("16 MiB"), "{error}");
    }

    #[test]
    fn protobuf_bytes_are_independent_snapshots() {
        run(r#"
            local input = bytes.view(string.char(10, 3) .. 'abc')
            local m = protobuf.decode(input)
            input[3] = 120
            assert(protobuf.as(m[1], 'string') == 'abc')
            local payload = protobuf.as(m[1], 'bytes')
            payload[1] = 121
            assert(protobuf.as(m[1], 'string') == 'abc')
            m[1].value[2] = 122
            assert(payload:to_string() == 'ybc')
            assert(protobuf.as(m[1], 'string') == 'azc')
        "#);
    }

    #[test]
    fn protobuf_rejects_malformed_wire_data_with_offsets() {
        let (lua, _) = safe_lua().unwrap();
        for raw in [
            vec![0],
            vec![6],
            vec![7],
            vec![8],
            vec![8, 128],
            [vec![8], vec![255; 9], vec![2]].concat(),
            [vec![8], vec![128; 10], vec![0]].concat(),
            vec![9, 0],
            vec![13, 0],
            vec![10],
            vec![10, 3, 1],
            [vec![10], vec![255; 9], vec![1]].concat(),
            vec![128, 128, 128, 128, 16, 0],
            vec![12],
            vec![11],
            vec![11, 20],
            vec![10, 0, 0],
        ] {
            lua.globals()
                .set("raw", lua.create_string(&raw).unwrap())
                .unwrap();
            let error = lua
                .load("return protobuf.decode(raw)")
                .eval::<mlua::Value>()
                .unwrap_err();
            assert!(error.to_string().contains("byte"), "{raw:?}: {error}");
        }
    }

    #[test]
    fn protobuf_validates_conversions_arguments_and_read_only_module() {
        run(r#"
            local m = protobuf.decode(string.char(8, 1, 18, 1, 255, 26, 1, 0))
            local function fails(fn) assert(not pcall(fn)) end
            fails(function() protobuf.decode({}) end)
            fails(function() protobuf.get(m, 0) end)
            fails(function() protobuf.get(m, 536870912) end)
            fails(function() protobuf.get(m, '1') end)
            fails(function() protobuf.get(m, 1.5) end)
            fails(function() protobuf.get(m, 1, 0) end)
            fails(function() protobuf.get(m, 1, '1') end)
            fails(function() protobuf.as(m[1], 'string') end)
            fails(function() protobuf.as(m[2], 'uint64') end)
            fails(function() protobuf.as(m[2], 'string') end)
            fails(function() protobuf.as(m[3], 'message') end)
            fails(function() protobuf.as(m[1], 'sint64') end)
            fails(function() protobuf.as(m[1], 'packed:uint64') end)
            fails(function() protobuf.as(m[1], 1) end)
            fails(function() protobuf.as(nil, 'bytes') end)
            fails(function() protobuf.as({wire=0, value='18446744073709551616'}, 'uint64') end)
            fails(function() protobuf.as({wire=0, value=1}, 'uint64') end)
            fails(function() protobuf.decode = nil end)
            fails(function() setmetatable(protobuf, {}) end)
            local text = '中文\0\n'
            local string_field = protobuf.decode(string.char(10, #text) .. text)[1]
            assert(protobuf.as(string_field, 'string') == text)
        "#);
    }

    #[test]
    fn protobuf_bounds_fields_groups_input_and_sandbox_memory() {
        let (lua, _) = safe_lua().unwrap();
        for (raw, reason) in [
            ([vec![11; 65], vec![12; 65]].concat(), "depth"),
            (
                [vec![11], [8, 0].repeat(10_000), vec![12]].concat(),
                "field",
            ),
            ([8, 0].repeat(10_001), "field"),
        ] {
            lua.globals()
                .set("raw", lua.create_string(raw).unwrap())
                .unwrap();
            let error = lua
                .load("return protobuf.decode(raw)")
                .eval::<mlua::Value>()
                .unwrap_err();
            assert!(error.to_string().contains(reason), "{error}");
        }
        lua.globals()
            .set(
                "raw",
                lua.create_string([vec![11; 64], vec![12; 64]].concat())
                    .unwrap(),
            )
            .unwrap();
        lua.load("assert(#protobuf.decode(raw) == 1)")
            .exec()
            .unwrap();

        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(16 * 1024 * 1024 + 1).unwrap();
        lua.globals()
            .set(
                "large",
                Source::file(file.path()).unwrap().view(&lua).unwrap(),
            )
            .unwrap();
        let error = lua
            .load("return protobuf.decode(large)")
            .eval::<mlua::Value>()
            .unwrap_err();
        assert!(error.to_string().contains("16 MiB"), "{error}");
        let (lua, _) = safe_lua().unwrap();
        let error = lua
            .load(
                r#"
            local input = bytes.view(string.rep(string.char(8, 0), 10000))
            local keep = {}
            for i = 1, 100 do keep[i] = protobuf.decode(input) end
        "#,
            )
            .exec()
            .unwrap_err();
        assert!(error.to_string().contains("memory"), "{error}");
    }

    #[test]
    fn protobuf_native_scans_share_the_execution_budget() {
        let (lua, _) = safe_lua().unwrap();
        let error = lua
            .load(
                r#"
            local raw = string.rep(string.char(8, 0), 10000)
            for _ = 1, 11 do protobuf.decode(raw) end
        "#,
            )
            .exec()
            .unwrap_err();
        assert!(error.to_string().contains("work limit"), "{error}");

        let (lua, _) = safe_lua().unwrap();
        let error = lua
            .load(
                r#"
            local m = protobuf.decode(string.rep(string.char(8, 0), 10000))
            for _ = 1, 10 do protobuf.get(m, 2) end
        "#,
            )
            .exec()
            .unwrap_err();
        assert!(error.to_string().contains("work limit"), "{error}");
    }

    #[test]
    fn protobuf_handles_window_boundaries_and_fragmented_edits() {
        run(r#"
            local prefix = string.rep(string.char(8, 0), 2047)
            local raw = prefix .. string.char(16, 150, 1, 25)
                .. string.rep(string.char(255), 8) .. string.char(34, 3) .. 'abc'
            local b = bytes.view(raw)
            b[4096] = 150
            local m = protobuf.decode(b)
            assert(#m == 2050 and protobuf.as(protobuf.get(m, 2), 'uint64') == '150')
            assert(protobuf.get(m, 3).value == '18446744073709551615')
            assert(protobuf.as(protobuf.get(m, 4), 'string') == 'abc')
        "#);
    }

    #[test]
    fn protobuf_reads_file_payloads_without_materializing_them() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        // A message exactly at the input limit; the payload stays file-backed.
        file.write_all(&[10, 251, 255, 255, 7]).unwrap();
        file.as_file().set_len(16 * 1024 * 1024).unwrap();
        let (lua, _) = safe_lua().unwrap();
        lua.globals()
            .set(
                "data",
                Source::file(file.path()).unwrap().view(&lua).unwrap(),
            )
            .unwrap();
        lua.load(
            r#"
            local m = protobuf.decode(data)
            local b = protobuf.as(m[1], 'bytes')
            assert(#b == 16 * 1024 * 1024 - 5 and b[1] == 0 and b[#b] == 0)
            b[1] = 7
            assert(m[1].value[1] == 0 and data[6] == 0)
        "#,
        )
        .exec()
        .unwrap();
        assert!(lua.used_memory() < 1024 * 1024);
    }
}
