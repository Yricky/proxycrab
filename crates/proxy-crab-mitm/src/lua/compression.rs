//! Standalone Web Content-Encoding codecs; only the returned Bytes snapshot is changed.
use std::io::{self, BufRead, BufReader, Read, Write};

use mlua::{
    Error as LuaError, Lua, LuaString, MetaMethod, Table, UserData, UserDataMethods, Value,
};

use super::{
    INSTRUCTION_LIMIT, InstructionCounter,
    bytes::{BytesView, Charge},
};

const BLOCK: usize = 64 * 1024;

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let functions = lua.create_table()?;
    for (name, compress) in [("compress", true), ("decompress", false)] {
        functions.set(
            name,
            lua.create_function(move |lua, (data, encoding): (Value, Value)| {
                transform(lua, data, encoding, compress)
            })?,
        )?;
    }
    lua.globals().set("compression", Module(functions))
}

struct Module(Table);
impl UserData for Module {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |_, this, key: Value| {
            this.0.raw_get::<Value>(key)
        });
        methods.add_meta_method(MetaMethod::NewIndex, |_, _, _: (Value, Value)| {
            Err::<(), _>(LuaError::runtime(
                "attempt to modify read-only compression module",
            ))
        });
    }
}

fn work(lua: &Lua, size: usize) -> mlua::Result<()> {
    let units = u32::try_from(size.div_ceil(1024).max(1))
        .map_err(|_| LuaError::runtime("compression work limit exceeded"))?;
    if lua
        .app_data_ref::<InstructionCounter>()
        .expect("instruction counter")
        .add(units)
        > INSTRUCTION_LIMIT
    {
        return Err(LuaError::runtime("compression work limit exceeded"));
    }
    Ok(())
}

struct Input<'a> {
    lua: &'a Lua,
    view: BytesView,
    pos: usize,
}
impl Read for Input<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = buffer.len().min(BLOCK).min(self.view.len - self.pos);
        if count != 0 {
            work(self.lua, count).map_err(io::Error::other)?;
            self.view
                .read(self.pos, &mut buffer[..count])
                .map_err(io::Error::other)?;
            self.pos += count;
        }
        Ok(count)
    }
}

// Payloads are Lua allocations from the outset, avoiding whole-output copies. Charge the
// chunk vector separately; BytesView charges its own range metadata when constructed.
struct Output<'a> {
    lua: &'a Lua,
    chunks: Vec<LuaString>,
    charge: Charge,
}
impl Write for Output<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let count = buffer.len().min(BLOCK);
        if count == 0 {
            return Ok(0);
        }
        work(self.lua, count).map_err(io::Error::other)?;
        if self.chunks.len() == self.chunks.capacity() {
            let capacity = self.chunks.capacity().max(4) * 2;
            self.charge
                .grow(
                    self.lua,
                    (capacity - self.chunks.capacity()) * std::mem::size_of::<LuaString>(),
                )
                .map_err(io::Error::other)?;
            self.chunks.reserve_exact(capacity - self.chunks.len());
        }
        self.chunks.push(
            self.lua
                .create_string(&buffer[..count])
                .map_err(io::Error::other)?,
        );
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn transform(lua: &Lua, data: Value, encoding: Value, compress: bool) -> mlua::Result<BytesView> {
    let Value::String(encoding) = encoding else {
        return Err(LuaError::runtime("compression encoding must be a string"));
    };
    let encoding = encoding.to_str()?;
    let encoding = encoding.trim();
    let encoding = ["gzip", "deflate", "br", "zstd"]
        .into_iter()
        .find(|name| encoding.eq_ignore_ascii_case(name))
        .ok_or_else(|| LuaError::runtime("unsupported compression encoding"))?;
    let view = BytesView::input(lua, data)?;
    if !compress && view.len == 0 {
        return Err(LuaError::runtime("empty compressed input"));
    }
    work(lua, 0)?;
    // Bounded input buffering, codec transfer buffering and io::copy's transfer buffer.
    let _buffers = Charge::new(lua, 3 * BLOCK)?;
    let input = Input { lua, view, pos: 0 };
    let mut output = Output {
        lua,
        chunks: Vec::new(),
        charge: Charge::new(lua, 0)?,
    };
    if compress {
        let mut reader: Box<dyn Read + '_> = match encoding {
            "gzip" => Box::new(flate2::read::GzEncoder::new(
                input,
                flate2::Compression::new(6),
            )),
            "deflate" => Box::new(flate2::read::ZlibEncoder::new(
                input,
                flate2::Compression::new(6),
            )),
            "br" => Box::new(brotli::CompressorReader::new(input, BLOCK, 5, 22)),
            "zstd" => {
                Box::new(zstd::stream::read::Encoder::new(input, 3).map_err(LuaError::external)?)
            }
            _ => unreachable!(),
        };
        io::copy(&mut reader, &mut output).map_err(LuaError::external)?;
    } else {
        match encoding {
            "gzip" => {
                let mut decoder =
                    flate2::bufread::MultiGzDecoder::new(BufReader::with_capacity(BLOCK, input));
                io::copy(&mut decoder, &mut output).map_err(LuaError::external)?;
            }
            "deflate" => {
                let mut decoder =
                    flate2::bufread::ZlibDecoder::new(BufReader::with_capacity(BLOCK, input));
                io::copy(&mut decoder, &mut output).map_err(LuaError::external)?;
                if !decoder
                    .into_inner()
                    .fill_buf()
                    .map_err(LuaError::external)?
                    .is_empty()
                {
                    return Err(LuaError::runtime("trailing data after deflate stream"));
                }
            }
            "br" => {
                // write_all rejects unconsumed trailing bytes; close validates completion.
                let mut decoder = brotli::DecompressorWriter::new(&mut output, BLOCK);
                let mut input = input;
                io::copy(&mut input, &mut decoder).map_err(LuaError::external)?;
                decoder.close().map_err(LuaError::external)?;
            }
            "zstd" => {
                let mut decoder = zstd::stream::read::Decoder::with_buffer(
                    BufReader::with_capacity(BLOCK, input),
                )
                .map_err(LuaError::external)?;
                io::copy(&mut decoder, &mut output).map_err(LuaError::external)?;
            }
            _ => unreachable!(),
        }
    }
    BytesView::strings(lua, output.chunks.iter().cloned())
}
