use mlua::{Error as LuaError, Lua, Value};

use super::{INSTRUCTION_LIMIT, InstructionCounter, bytes::Charge};
use crate::storage::BodySource;

pub(super) struct Encoding {
    values: Option<Vec<String>>,
    _charge: Option<Charge>,
}

impl Encoding {
    pub(super) fn as_deref(&self) -> Option<&[String]> {
        self.values.as_deref()
    }
}

pub(super) fn argument(lua: &Lua, value: Value) -> mlua::Result<Encoding> {
    match value {
        Value::Nil => Ok(Encoding {
            values: None,
            _charge: None,
        }),
        Value::String(value) => from_string(lua, &value.to_str()?),
        _ => Err(LuaError::runtime("body encoding must be a string or nil")),
    }
}

pub(super) fn from_string(lua: &Lua, value: &str) -> mlua::Result<Encoding> {
    let count = value.bytes().filter(|&byte| byte == b',').count() + 1;
    let units = u32::try_from(count + value.len().div_ceil(1024))
        .map_err(|_| LuaError::runtime("body encoding work limit exceeded"))?;
    if lua
        .app_data_ref::<InstructionCounter>()
        .expect("instruction counter")
        .add(units)
        > INSTRUCTION_LIMIT
    {
        return Err(LuaError::runtime("body encoding work limit exceeded"));
    }
    // Cover parser buffers and copied range/cache encoding metadata while the getter runs.
    let size = count
        .checked_mul(3 * std::mem::size_of::<String>())
        .and_then(|n| n.checked_add(value.len().saturating_mul(3)))
        .ok_or_else(|| LuaError::runtime("body encoding memory size overflow"))?;
    let charge = Charge::new(lua, size)?;
    Ok(Encoding {
        values: Some(parse(value)?),
        _charge: Some(charge),
    })
}

pub(super) fn parse(value: &str) -> mlua::Result<Vec<String>> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let mut encodings = Vec::with_capacity(value.bytes().filter(|&byte| byte == b',').count() + 1);
    for item in value.split(',') {
        let item = item.trim().to_ascii_lowercase();
        match item.as_str() {
            "identity" => {}
            "gzip" | "br" | "deflate" | "zstd" => encodings.push(item),
            _ => return Err(LuaError::runtime("invalid body content-encoding")),
        }
    }
    Ok(encodings)
}

pub(super) fn apply(
    mut source: BodySource,
    encoding: Option<&[String]>,
) -> mlua::Result<BodySource> {
    source.content_encodings = match encoding {
        Some(encoding) => encoding.to_vec(),
        None => parse(&source.content_encodings.join(","))?,
    };
    Ok(source)
}
