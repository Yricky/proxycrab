//! Memory-only proto compilation and typed Lua conversion. No JSON intermediates or filesystem resolver.
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

use miette::Diagnostic;
use mlua::{IntoLua, Lua, LuaString, Table, UserData, UserDataMethods, Value};
use protox::{
    Compiler,
    file::{File, FileResolver},
    prost::Message,
    prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor},
};
use sha2::{Digest, Sha256};

use super::{FIELD_LIMIT, GROUP_DEPTH_LIMIT, LuaError, MEMORY_LIMIT, charge};

mod scan;
mod value;
use crate::lua::bytes::{BytesView, Charge};
use scan::scan;
use value::{Budget, lua_to_message, message_to_lua};

const FILE_LIMIT: usize = 64;
const SOURCE_LIMIT: usize = 256 * 1024;
const TOTAL_SOURCE_LIMIT: usize = 1024 * 1024;
const CACHE_LIMIT: usize = 4;

#[derive(Default)]
pub(super) struct Instance {
    files: BTreeMap<String, SourceFile>,
}
struct SourceFile {
    text: LuaString,
    _memory: Charge,
}
struct Compiled {
    key: [u8; 32],
    pool: DescriptorPool,
    _memory: Charge,
}
#[derive(Default)]
struct Cache(Mutex<VecDeque<Arc<Compiled>>>);
struct Schema {
    compiled: Arc<Compiled>,
    options: Options,
}
#[derive(Clone, Copy)]
struct Options {
    add_default: bool,
    enum_names: bool,
}

impl Options {
    fn parse(lua: &Lua, options: Option<Table>) -> mlua::Result<Self> {
        let mut result = Self {
            add_default: false,
            enum_names: true,
        };
        if let Some(options) = options {
            for pair in options.pairs::<Value, Value>() {
                charge(lua, 1)?;
                match pair? {
                    (Value::String(key), Value::Boolean(value))
                        if key.to_str()? == "add_default" =>
                    {
                        result.add_default = value
                    }
                    (Value::String(key), Value::String(value)) if key.to_str()? == "enum_type" => {
                        result.enum_names = match value.to_str()?.as_ref() {
                            "name" => true,
                            "number" => false,
                            _ => {
                                return Err(LuaError::runtime(
                                    "protobuf enum_type must be name or number",
                                ));
                            }
                        };
                    }
                    _ => {
                        return Err(LuaError::runtime(
                            "protobuf options accept only add_default:boolean and enum_type:name/number",
                        ));
                    }
                }
            }
        }
        Ok(result)
    }
}

impl UserData for Instance {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("install", |lua, this, (name, text): (String, LuaString)| {
            if name.len() > 255 || !name.ends_with(".proto") || name.contains('\\') || name.bytes().any(|b| b.is_ascii_control())
                || name.split('/').any(|part| matches!(part,""|"."|"..")) {
                return Err(LuaError::runtime("protobuf filename must be a relative .proto path without empty, . or .. segments"));
            }
            text.to_str()?;
            let size = text.as_bytes().len();
            if size > SOURCE_LIMIT { return Err(LuaError::runtime("protobuf source exceeds 256 KiB")); }
            let total = this.files.iter().filter(|(key,_)| *key != &name).map(|(_,file)| file.text.as_bytes().len()).sum::<usize>() + size;
            if total > TOTAL_SOURCE_LIMIT || (!this.files.contains_key(&name) && this.files.len() >= FILE_LIMIT) {
                return Err(LuaError::runtime("protobuf instance exceeds 64 files or 1 MiB source"));
            }
            charge(lua, size.div_ceil(1024) as u32 + 1)?;
            let memory = Charge::new(lua, 256 + name.len())?;
            this.files.insert(name, SourceFile { text, _memory: memory });
            Ok(())
        });
        methods.add_method("compile", |lua, this, options: Option<Table>| {
            let options = Options::parse(lua, options)?;
            Ok(Schema {
                compiled: this.compile(lua)?,
                options,
            })
        });
    }
}

impl Instance {
    fn compile(&self, lua: &Lua) -> mlua::Result<Arc<Compiled>> {
        if self.files.is_empty() {
            return Err(LuaError::runtime(
                "protobuf instance has no installed files",
            ));
        }
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut name_size = 0;
        let mut name_reservation = 0usize;
        let mut tokens = 0;
        for (name, file) in &self.files {
            let text = file.text.to_str()?;
            size += text.len();
            name_size += name.len();
            let stats = source_tokens(&text)?;
            tokens += stats.0;
            name_reservation = name_reservation.saturating_add(stats.2);
            hash.update(name.len().to_le_bytes());
            hash.update(name.as_bytes());
            hash.update(text.len().to_le_bytes());
            hash.update(text.as_bytes());
        }
        charge(
            lua,
            tokens as u32 + (size + name_size).div_ceil(1024) as u32 + self.files.len() as u32,
        )?;
        let key: [u8; 32] = hash.finalize().into();
        if lua.app_data_ref::<Cache>().is_none() {
            lua.set_app_data(Cache::default());
        }
        {
            let cache = lua.app_data_ref::<Cache>().unwrap();
            let mut items = cache.0.lock().unwrap();
            if let Some(index) = items.iter().position(|item| item.key == key) {
                let compiled = items.remove(index).unwrap();
                items.push_back(compiled.clone());
                return Ok(compiled);
            }
            // Drop cached references before reserving the next compiler's native working space.
            if items.len() >= CACHE_LIMIT {
                items.pop_front();
            }
        }
        // Conservative reservation covers parser ASTs, descriptors and compiler working copies.
        // The retained reservation also bounds VM-local cache/native descriptor memory.
        let reservation = ((size + name_size) * 4 + tokens * 512 + self.files.len() * 1024 + 4096)
            .saturating_add(name_reservation);
        let memory = loop {
            match Charge::new(lua, reservation) {
                Ok(memory) => break memory,
                Err(error) => {
                    let cache = lua.app_data_ref::<Cache>().unwrap();
                    let evicted = cache.0.lock().unwrap().pop_front();
                    if evicted.is_none() {
                        return Err(error);
                    }
                    drop(evicted);
                }
            }
        };
        let files = self
            .files
            .iter()
            .map(|(name, file)| Ok((name.clone(), file.text.to_str()?.to_string())))
            .collect::<mlua::Result<BTreeMap<_, _>>>()?;
        let mut compiler = Compiler::with_file_resolver(MemoryFiles(files));
        compiler
            .open_files(self.files.keys())
            .map_err(|error| compile_error(error, &self.files))?;
        let compiled = Arc::new(Compiled {
            key,
            pool: compiler.descriptor_pool(),
            _memory: memory,
        });
        let cache = lua.app_data_ref::<Cache>().unwrap();
        cache.0.lock().unwrap().push_back(compiled.clone());
        Ok(compiled)
    }
}

struct MemoryFiles(BTreeMap<String, String>);
impl FileResolver for MemoryFiles {
    fn open_file(&self, name: &str) -> Result<File, protox::Error> {
        let source = self
            .0
            .get(name)
            .ok_or_else(|| protox::Error::file_not_found(name))?;
        let (_, explicit, _) =
            source_tokens(source).map_err(|e| protox::Error::new(e.to_string()))?;
        if explicit {
            File::from_source(name, source)
        } else {
            File::from_source(name, &format!("syntax = \"proto3\";\n{source}"))
        }
    }
}

fn compile_error(error: protox::Error, files: &BTreeMap<String, SourceFile>) -> LuaError {
    let file = error.file().unwrap_or("<proto>");
    if let (Some(source), Some(label)) = (
        error.source_code(),
        error.labels().and_then(|mut labels| labels.next()),
    ) && let Ok(span) = source.read_span(label.inner(), 0, 0)
    {
        let injected = files
            .get(file)
            .and_then(|file| file.text.to_str().ok())
            .and_then(|text| source_tokens(&text).ok())
            .is_some_and(|(_, explicit, _)| !explicit);
        let line = (span.line() + 1)
            .saturating_sub(usize::from(injected))
            .max(1);
        return LuaError::runtime(format!("{file}:{line}:{}: {error}", span.column() + 1));
    }
    LuaError::runtime(format!("{file}: {error}"))
}

// A lexical preflight limits compiler recursion/work and detects the initial syntax statement.
// Strings/comments cannot introduce declarations or braces. Full syntax validation stays in protox.
fn source_tokens(source: &str) -> mlua::Result<(usize, bool, usize)> {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut tokens = 0usize;
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    let mut max_identifier = 0usize;
    let mut package_parts = 0usize;
    let mut in_package = false;
    let mut explicit = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i..].starts_with(b"/*") {
            i += 2;
            while i < bytes.len() && !bytes[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        tokens += 1;
        if tokens > 50_000 {
            return Err(LuaError::runtime("protobuf source token limit exceeded"));
        }
        let start = i;
        match bytes[i] {
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i = (i + 2).min(bytes.len());
                    } else {
                        let end = bytes[i] == quote;
                        i += 1;
                        if end {
                            break;
                        }
                    }
                }
            }
            b'{' | b'[' | b'(' => {
                depth += 1;
                max_depth = max_depth.max(depth);
                if depth > GROUP_DEPTH_LIMIT {
                    return Err(LuaError::runtime("protobuf source nesting exceeds 64"));
                }
                i += 1;
            }
            b'}' | b']' | b')' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                max_identifier = max_identifier.max(i - start);
                if depth == 0 && &bytes[start..i] == b"package" {
                    in_package = true;
                } else if in_package {
                    package_parts += 1;
                }
            }
            b';' => {
                in_package = false;
                i += 1;
            }
            _ => i += 1,
        }
        if tokens == 1 {
            explicit = matches!(&bytes[start..i], b"syntax" | b"edition");
        }
    }
    // Qualified names can expand far beyond source size (long package/nested names
    // repeated across many descriptors). Reserve that expansion before compiling.
    let names = tokens
        .saturating_mul(max_identifier)
        .saturating_mul(max_depth + package_parts + 1)
        .saturating_mul(4);
    Ok((tokens, explicit, names))
}

impl UserData for Schema {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("decode", |lua, this, (name, data): (String, Value)| {
            let desc = this.message(&name)?;
            let input = BytesView::input(lua, data)?;
            if input.len > MEMORY_LIMIT {
                return Err(LuaError::runtime("protobuf input exceeds the 16 MiB limit"));
            }
            let mut count = 0;
            scan(lua, input.clone(), Some(&desc), 0, &mut count)?;
            charge(lua, input.len.div_ceil(1024) as u32)?;
            let _memory = Charge::new(lua, input.len * 3 + count * 512 + 512)?;
            let mut bytes = vec![0; input.len];
            input.read(0, &mut bytes)?;
            let message =
                DynamicMessage::decode(desc, bytes.as_slice()).map_err(LuaError::external)?;
            message_to_lua(lua, &message, this.options, 0)?.into_lua(lua)
        });
        methods.add_method("encode", |lua, this, (name, value): (String, Table)| {
            let desc = this.message(&name)?;
            let mut budget = Budget {
                memory: Charge::new(lua, 512)?,
                count: 0,
            };
            let message = lua_to_message(lua, desc, value, 0, &mut budget)?;
            let len = message.encoded_len();
            if len > MEMORY_LIMIT {
                return Err(LuaError::runtime(
                    "protobuf output exceeds the 16 MiB limit",
                ));
            }
            charge(lua, len.div_ceil(1024) as u32)?;
            budget.memory.grow(lua, len)?;
            BytesView::string(lua, lua.create_string(message.encode_to_vec())?)?.into_lua(lua)
        });
    }
}
impl Schema {
    fn message(&self, name: &str) -> mlua::Result<MessageDescriptor> {
        self.compiled
            .pool
            .get_message_by_name(name)
            .ok_or_else(|| LuaError::runtime(format!("unknown protobuf message type {name:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::{Cache, Schema};
    use crate::lua::safe_lua;
    use std::sync::Arc;

    #[test]
    fn compilation_cache_reuses_descriptors_but_not_options_and_is_bounded() {
        let (lua, _) = safe_lua().unwrap();
        let (first, second) = lua
            .load(
                r#"
            local inst=protobuf.instance()
            inst:install('m.proto','message M { int32 n=1; }')
            return inst:compile(), inst:compile({add_default=true})
        "#,
            )
            .eval::<(mlua::AnyUserData, mlua::AnyUserData)>()
            .unwrap();
        {
            let first = first.borrow::<Schema>().unwrap();
            let second = second.borrow::<Schema>().unwrap();
            assert!(Arc::ptr_eq(&first.compiled, &second.compiled));
            assert!(!first.options.add_default && second.options.add_default);
        }
        lua.load(
            r#"
            for i=1,10 do
                local inst=protobuf.instance()
                inst:install('m.proto','message M'..i..'{}')
                inst:compile()
            end
        "#,
        )
        .exec()
        .unwrap();
        assert_eq!(
            lua.app_data_ref::<Cache>().unwrap().0.lock().unwrap().len(),
            4
        );
    }
}
