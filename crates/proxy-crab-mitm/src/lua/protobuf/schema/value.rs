//! Typed protobuf values mapped directly to/from Lua, with no JSON intermediary.
use super::super::wire::{decimal_u64, dense_array};
use super::{FIELD_LIMIT, GROUP_DEPTH_LIMIT, MEMORY_LIMIT, Options, charge};
use crate::lua::bytes::{BytesView, Charge};
use mlua::{Error as LuaError, IntoLua, Lua, Table, Value};
use protox::prost_reflect::{
    DynamicMessage, Kind, MapKey, MessageDescriptor, ReflectMessage, Value as PbValue,
};
use std::collections::{HashMap, HashSet};

pub(super) fn message_to_lua(
    lua: &Lua,
    message: &DynamicMessage,
    options: Options,
    depth: usize,
) -> mlua::Result<Table> {
    if depth > GROUP_DEPTH_LIMIT {
        return Err(LuaError::runtime("protobuf message depth exceeds 64"));
    }
    let result = lua.create_table()?;
    for field in message.descriptor().fields() {
        charge(lua, 1)?;
        let present = message.has_field(&field);
        if !present
            && (!options.add_default
                || field.containing_oneof().is_some()
                    && !field.field_descriptor_proto().proto3_optional()
                || matches!(field.kind(), Kind::Message(_)) && !field.is_map() && !field.is_list())
        {
            continue;
        }
        let value = message.get_field(&field);
        result.raw_set(
            field.name(),
            pb_value_to_lua(lua, &value, &field.kind(), options, depth)?,
        )?;
    }
    Ok(result)
}
fn pb_value_to_lua(
    lua: &Lua,
    value: &PbValue,
    kind: &Kind,
    options: Options,
    depth: usize,
) -> mlua::Result<Value> {
    charge(lua, 1)?;
    Ok(match value {
        PbValue::Bool(v) => Value::Boolean(*v),
        PbValue::I32(v) => Value::Integer(i64::from(*v)),
        PbValue::U32(v) => Value::Integer(i64::from(*v)),
        PbValue::I64(v) => v.to_string().into_lua(lua)?,
        PbValue::U64(v) => v.to_string().into_lua(lua)?,
        PbValue::F32(v) => Value::Number(f64::from(*v)),
        PbValue::F64(v) => Value::Number(*v),
        PbValue::String(v) => v.as_str().into_lua(lua)?,
        PbValue::Bytes(v) => BytesView::string(lua, lua.create_string(v)?)?.into_lua(lua)?,
        PbValue::EnumNumber(v) => {
            if options.enum_names
                && let Kind::Enum(desc) = kind
                && let Some(value) = desc.get_value(*v)
            {
                return value.name().into_lua(lua);
            }
            Value::Integer(i64::from(*v))
        }
        PbValue::Message(v) => message_to_lua(lua, v, options, depth + 1)?.into_lua(lua)?,
        PbValue::List(values) => {
            let table = lua.create_table_with_capacity(values.len(), 0)?;
            for (i, v) in values.iter().enumerate() {
                table.raw_set(i + 1, pb_value_to_lua(lua, v, kind, options, depth)?)?;
            }
            table.into_lua(lua)?
        }
        PbValue::Map(values) => {
            let Kind::Message(entry) = kind else {
                unreachable!()
            };
            let kind = entry.map_entry_value_field().kind();
            let table = lua.create_table_with_capacity(0, values.len())?;
            for (key, v) in values {
                table.raw_set(
                    map_key_to_lua(lua, key)?,
                    pb_value_to_lua(lua, v, &kind, options, depth)?,
                )?;
            }
            table.into_lua(lua)?
        }
    })
}
fn map_key_to_lua(lua: &Lua, key: &MapKey) -> mlua::Result<Value> {
    match key {
        MapKey::Bool(v) => v.into_lua(lua),
        MapKey::I32(v) => v.into_lua(lua),
        MapKey::U32(v) => v.into_lua(lua),
        MapKey::I64(v) => v.to_string().into_lua(lua),
        MapKey::U64(v) => v.to_string().into_lua(lua),
        MapKey::String(v) => v.as_str().into_lua(lua),
    }
}

pub(super) struct Budget {
    pub(super) memory: Charge,
    pub(super) count: usize,
}
impl Budget {
    fn step(&mut self, lua: &Lua, size: usize) -> mlua::Result<()> {
        charge(lua, 1 + size.div_ceil(1024) as u32)?;
        self.count += 1;
        if self.count > FIELD_LIMIT {
            return Err(LuaError::runtime("protobuf field count exceeds 10000"));
        }
        self.memory.grow(lua, 512 + size)
    }
}
pub(super) fn lua_to_message(
    lua: &Lua,
    desc: MessageDescriptor,
    table: Table,
    depth: usize,
    budget: &mut Budget,
) -> mlua::Result<DynamicMessage> {
    if depth > GROUP_DEPTH_LIMIT {
        return Err(LuaError::runtime(
            "protobuf message depth exceeds 64 (or cyclic table)",
        ));
    }
    budget.step(lua, 0)?;
    let mut message = DynamicMessage::new(desc.clone());
    let mut oneofs = HashSet::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let Value::String(key) = key else {
            return Err(LuaError::runtime(
                "protobuf message keys must be field names",
            ));
        };
        let key = key.to_str()?;
        let field = desc.get_field_by_name(&key).ok_or_else(|| {
            LuaError::runtime(format!("unknown protobuf field {}.{key}", desc.full_name()))
        })?;
        if let Some(oneof) = field.containing_oneof()
            && !oneofs.insert(oneof.full_name().to_owned())
        {
            return Err(LuaError::runtime(format!(
                "multiple members of protobuf oneof {}",
                oneof.full_name()
            )));
        }
        let kind = field.kind();
        let value = if field.is_map() {
            let Value::Table(table) = value else {
                return Err(LuaError::runtime("protobuf map must be a table"));
            };
            let Kind::Message(entry) = kind else {
                unreachable!()
            };
            let key_kind = entry.map_entry_key_field().kind();
            let value_kind = entry.map_entry_value_field().kind();
            let mut map = HashMap::new();
            for pair in table.pairs::<Value, Value>() {
                budget.step(lua, 0)?;
                let (key, value) = pair?;
                let key = lua_to_map_key(lua, key, &key_kind, depth, budget)?;
                if map
                    .insert(key, lua_to_value(lua, value, &value_kind, depth, budget)?)
                    .is_some()
                {
                    return Err(LuaError::runtime("duplicate normalized protobuf map key"));
                }
            }
            PbValue::Map(map)
        } else if field.is_list() {
            let Value::Table(table) = value else {
                return Err(LuaError::runtime(
                    "protobuf repeated field must be an array",
                ));
            };
            let len = dense_array(lua, &table)?;
            let mut values = Vec::new();
            for i in 1..=len {
                values.push(lua_to_value(lua, table.raw_get(i)?, &kind, depth, budget)?);
            }
            PbValue::List(values)
        } else {
            lua_to_value(lua, value, &kind, depth, budget)?
        };
        message
            .try_set_field(&field, value)
            .map_err(LuaError::external)?;
    }
    for field in desc.fields() {
        charge(lua, 1)?;
        if field.is_required() && !message.has_field(&field) {
            return Err(LuaError::runtime(format!(
                "missing required protobuf field {}",
                field.full_name()
            )));
        }
    }
    Ok(message)
}
fn lua_to_value(
    lua: &Lua,
    value: Value,
    kind: &Kind,
    depth: usize,
    budget: &mut Budget,
) -> mlua::Result<PbValue> {
    budget.step(lua, 0)?;
    let invalid = || LuaError::runtime(format!("invalid protobuf value for {kind:?}"));
    Ok(match (kind, value) {
        (Kind::Bool, Value::Boolean(v)) => PbValue::Bool(v),
        (Kind::Int32 | Kind::Sint32 | Kind::Sfixed32, Value::Integer(v)) => {
            PbValue::I32(i32::try_from(v).map_err(|_| invalid())?)
        }
        (Kind::Uint32 | Kind::Fixed32, Value::Integer(v)) => {
            PbValue::U32(u32::try_from(v).map_err(|_| invalid())?)
        }
        (Kind::Int64 | Kind::Sint64 | Kind::Sfixed64, Value::String(v)) => {
            let text = v.to_str()?;
            let digits = text.strip_prefix('-').unwrap_or(&text);
            if digits.is_empty() || digits.len() > 19 || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(invalid());
            }
            PbValue::I64(text.parse().map_err(|_| invalid())?)
        }
        (Kind::Uint64 | Kind::Fixed64, v) => PbValue::U64(decimal_u64(v)?),
        (Kind::Float | Kind::Double, v @ (Value::Number(_) | Value::Integer(_))) => {
            let number = match v {
                Value::Number(v) => v,
                Value::Integer(v) => v as f64,
                _ => unreachable!(),
            };
            if matches!(kind, Kind::Float) {
                let small = number as f32;
                if number.is_finite() && !small.is_finite() {
                    return Err(invalid());
                }
                PbValue::F32(small)
            } else {
                PbValue::F64(number)
            }
        }
        (Kind::String, Value::String(v)) => {
            let text = v.to_str()?;
            budget.step(lua, text.len())?;
            PbValue::String(text.to_string())
        }
        (Kind::Bytes, v) => {
            let bytes = BytesView::input(lua, v)?;
            if bytes.len > MEMORY_LIMIT {
                return Err(LuaError::runtime("protobuf input exceeds the 16 MiB limit"));
            }
            budget.step(lua, bytes.len)?;
            let mut output = vec![0; bytes.len];
            bytes.read(0, &mut output)?;
            PbValue::Bytes(output.into())
        }
        (Kind::Enum(desc), Value::String(v)) => PbValue::EnumNumber(
            desc.get_value_by_name(&v.to_str()?)
                .ok_or_else(invalid)?
                .number(),
        ),
        (Kind::Enum(_), Value::Integer(v)) => {
            PbValue::EnumNumber(i32::try_from(v).map_err(|_| invalid())?)
        }
        (Kind::Message(desc), Value::Table(v)) => {
            PbValue::Message(lua_to_message(lua, desc.clone(), v, depth + 1, budget)?)
        }
        _ => return Err(invalid()),
    })
}
fn lua_to_map_key(
    lua: &Lua,
    value: Value,
    kind: &Kind,
    depth: usize,
    budget: &mut Budget,
) -> mlua::Result<MapKey> {
    Ok(match lua_to_value(lua, value, kind, depth, budget)? {
        PbValue::Bool(v) => MapKey::Bool(v),
        PbValue::I32(v) => MapKey::I32(v),
        PbValue::U32(v) => MapKey::U32(v),
        PbValue::I64(v) => MapKey::I64(v),
        PbValue::U64(v) => MapKey::U64(v),
        PbValue::String(v) => MapKey::String(v),
        _ => unreachable!(),
    })
}
