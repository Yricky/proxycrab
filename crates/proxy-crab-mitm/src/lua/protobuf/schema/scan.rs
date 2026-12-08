//! Bounded wire preflight before dynamic reflection allocates nested/packed collections.
use super::super::{Cursor, FIELD_LIMIT, GROUP_DEPTH_LIMIT, MAX_FIELD, charge};
use crate::lua::bytes::BytesView;
use mlua::{Error as LuaError, Lua};
use protox::prost_reflect::{Kind, MessageDescriptor};

// Count nested/packed wire entries before reflection allocates dynamic field collections.
pub(super) fn scan(
    lua: &Lua,
    input: BytesView,
    desc: Option<&MessageDescriptor>,
    depth: usize,
    count: &mut usize,
) -> mlua::Result<()> {
    if depth > GROUP_DEPTH_LIMIT {
        return Err(LuaError::runtime("protobuf message depth exceeds 64"));
    }
    let end = input.len;
    let mut cursor = Cursor {
        input,
        pos: 0,
        fields: 0,
        window: [0; 4096],
        window_start: 0,
        window_len: 0,
    };
    scan_cursor(lua, &mut cursor, desc, depth, count, None)?;
    debug_assert_eq!(cursor.pos, end);
    Ok(())
}
fn scan_cursor(
    lua: &Lua,
    cursor: &mut Cursor,
    desc: Option<&MessageDescriptor>,
    depth: usize,
    count: &mut usize,
    group: Option<u64>,
) -> mlua::Result<()> {
    while cursor.pos < cursor.input.len {
        charge(lua, 1)?;
        let tag = cursor.varint()?;
        let number = tag >> 3;
        let wire = tag & 7;
        if number == 0 || number > MAX_FIELD as u64 {
            return Err(cursor.error("invalid field number"));
        }
        if wire == 4 {
            if group == Some(number) {
                return Ok(());
            }
            return Err(cursor.error("unmatched end-group"));
        }
        *count += 1;
        if *count > FIELD_LIMIT {
            return Err(LuaError::runtime("protobuf field count exceeds 10000"));
        }
        // Reflection also recognizes declared extensions, even though Lua omits them.
        // Their packed/nested allocations must participate in the same preflight limits.
        let field = desc.and_then(|d| {
            d.get_field(number as u32)
                .map(|field| (field.kind(), field.is_list()))
                .or_else(|| {
                    d.get_extension(number as u32)
                        .map(|field| (field.kind(), field.is_list()))
                })
        });
        match wire {
            0 => {
                cursor.varint()?;
            }
            1 => {
                cursor.read::<8>()?;
            }
            5 => {
                cursor.read::<4>()?;
            }
            2 => {
                let len = cursor.varint()?;
                if len > (cursor.input.len - cursor.pos) as u64 {
                    return Err(cursor.error("truncated payload"));
                }
                let start = cursor.pos;
                cursor.pos += len as usize;
                if let Some((kind, is_list)) = field {
                    if let Kind::Message(child) = &kind {
                        scan(
                            lua,
                            cursor.input.slice(lua, start, cursor.pos)?,
                            Some(child),
                            depth + 1,
                            count,
                        )?;
                    } else if is_list && !matches!(kind, Kind::String | Kind::Bytes) {
                        let width = match kind {
                            Kind::Double | Kind::Fixed64 | Kind::Sfixed64 => 8,
                            Kind::Float | Kind::Fixed32 | Kind::Sfixed32 => 4,
                            _ => 0,
                        };
                        let mut packed = Cursor {
                            input: cursor.input.slice(lua, start, cursor.pos)?,
                            pos: 0,
                            fields: 0,
                            window: [0; 4096],
                            window_start: 0,
                            window_len: 0,
                        };
                        while packed.pos < packed.input.len {
                            charge(lua, 1)?;
                            *count += 1;
                            if *count > FIELD_LIMIT {
                                return Err(LuaError::runtime(
                                    "protobuf field count exceeds 10000",
                                ));
                            }
                            match width {
                                8 => {
                                    packed.read::<8>()?;
                                }
                                4 => {
                                    packed.read::<4>()?;
                                }
                                _ => {
                                    packed.varint()?;
                                }
                            }
                        }
                    }
                }
            }
            3 => {
                if depth >= GROUP_DEPTH_LIMIT {
                    return Err(LuaError::runtime("protobuf message depth exceeds 64"));
                }
                let child = field.and_then(|(kind, _)| {
                    if let Kind::Message(child) = kind {
                        Some(child)
                    } else {
                        None
                    }
                });
                scan_cursor(lua, cursor, child.as_ref(), depth + 1, count, Some(number))?;
            }
            _ => return Err(cursor.error("unsupported wire type")),
        }
    }
    if group.is_some() {
        return Err(cursor.error("missing end-group"));
    }
    Ok(())
}
