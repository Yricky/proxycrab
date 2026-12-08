//! Canonical encoding of the ordered wire tables returned by protobuf.decode.
use mlua::{IntoLua, Lua, Table, Value};

use super::{
    FIELD_LIMIT, GROUP_DEPTH_LIMIT, LuaError, MAX_FIELD, MEMORY_LIMIT, charge, positive_integer,
};
use crate::lua::bytes::{BytesView, Charge};

pub(super) fn encode(lua: &Lua, fields: Table) -> mlua::Result<Value> {
    let size = walk(lua, &fields, 0, &mut 0, &mut None)?;
    let _memory = Charge::new(lua, size)?;
    let mut output = Some(Vec::with_capacity(size));
    walk(lua, &fields, 0, &mut 0, &mut output)?;
    BytesView::string(lua, lua.create_string(output.unwrap())?)?.into_lua(lua)
}

pub(super) fn dense_array(lua: &Lua, table: &Table) -> mlua::Result<usize> {
    let len = table.raw_len();
    if len > FIELD_LIMIT {
        return Err(LuaError::runtime("protobuf field count exceeds 10000"));
    }
    let mut count = 0;
    for pair in table.clone().pairs::<Value, Value>() {
        charge(lua, 1)?;
        let (key, _) = pair?;
        if !matches!(key, Value::Integer(n) if n > 0 && n as usize <= len) {
            return Err(LuaError::runtime(
                "protobuf array must be dense with no extra keys",
            ));
        }
        count += 1;
    }
    if count != len {
        return Err(LuaError::runtime("protobuf array must be dense"));
    }
    Ok(len)
}

pub(super) fn decimal_u64(value: Value) -> mlua::Result<u64> {
    if let Value::String(text) = value {
        let bytes = text.as_bytes();
        if !bytes.is_empty()
            && bytes.len() <= 20
            && bytes.iter().all(u8::is_ascii_digit)
            && let Ok(number) = text.to_str()?.parse()
        {
            return Ok(number);
        }
    }
    Err(LuaError::runtime(
        "protobuf uint64 value must be an unsigned decimal string",
    ))
}

fn varint(value: u64, output: &mut Option<Vec<u8>>) -> usize {
    let mut value = value;
    let mut len = 0;
    loop {
        let byte = (value as u8 & 0x7f) | if value > 127 { 0x80 } else { 0 };
        if let Some(output) = output {
            output.push(byte);
        }
        len += 1;
        value >>= 7;
        if value == 0 {
            return len;
        }
    }
}

fn walk(
    lua: &Lua,
    fields: &Table,
    depth: usize,
    count: &mut usize,
    output: &mut Option<Vec<u8>>,
) -> mlua::Result<usize> {
    if depth > GROUP_DEPTH_LIMIT {
        return Err(LuaError::runtime(
            "protobuf group depth exceeds 64 (or cyclic table)",
        ));
    }
    let mut size = 0;
    for i in 1..=dense_array(lua, fields)? {
        charge(lua, 1)?;
        *count += 1;
        if *count > FIELD_LIMIT {
            return Err(LuaError::runtime("protobuf field count exceeds 10000"));
        }
        let field: Table = fields.raw_get(i)?;
        let number = positive_integer(field.raw_get("field")?, MAX_FIELD, "field number")? as u64;
        let wire = match field.raw_get::<Value>("wire")? {
            Value::Integer(n @ (0 | 1 | 2 | 3 | 5)) => n as u64,
            _ => return Err(LuaError::runtime("protobuf wire must be 0, 1, 2, 3 or 5")),
        };
        size += varint(number << 3 | wire, output);
        let value: Value = field.raw_get("value")?;
        size += match wire {
            0 => varint(decimal_u64(value)?, output),
            1 => {
                let bytes = decimal_u64(value)?.to_le_bytes();
                if let Some(output) = output {
                    output.extend_from_slice(&bytes);
                }
                8
            }
            2 => {
                let bytes = BytesView::input(lua, value)?;
                if bytes.len > MEMORY_LIMIT {
                    return Err(LuaError::runtime(
                        "protobuf output exceeds the 16 MiB limit",
                    ));
                }
                let length = varint(bytes.len as u64, output);
                charge(lua, bytes.len.div_ceil(1024) as u32)?;
                if let Some(output) = output {
                    let start = output.len();
                    output.resize(start + bytes.len, 0);
                    bytes.read(0, &mut output[start..])?;
                }
                length + bytes.len
            }
            3 => {
                let Value::Table(children) = value else {
                    return Err(LuaError::runtime("protobuf group value must be an array"));
                };
                walk(lua, &children, depth + 1, count, output)? + varint(number << 3 | 4, output)
            }
            5 => {
                let Value::Integer(n) = value else {
                    return Err(LuaError::runtime("protobuf fixed32 must be an integer"));
                };
                let n = u32::try_from(n)
                    .map_err(|_| LuaError::runtime("protobuf fixed32 out of range"))?;
                if let Some(output) = output {
                    output.extend_from_slice(&n.to_le_bytes());
                }
                4
            }
            _ => unreachable!(),
        };
        if size > MEMORY_LIMIT {
            return Err(LuaError::runtime(
                "protobuf output exceeds the 16 MiB limit",
            ));
        }
    }
    Ok(size)
}
