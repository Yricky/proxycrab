//! Raw-byte ciphers, digests, HMAC and strict Hex conversion for every Lua sandbox.
use aes::cipher::{
    BlockCipher, BlockDecryptMut, BlockEncryptMut, BlockSizeUser, KeyInit, KeyIvInit,
    block_padding::Pkcs7, consts::U16,
};
use hmac::{Hmac, Mac};
use mlua::{
    Error as LuaError, Lua, LuaString, MetaMethod, Table, UserData, UserDataMethods, Value,
};
use sha2::{Digest, Sha256, Sha512};
use sm3::Sm3;

use super::{
    INSTRUCTION_LIMIT, InstructionCounter, MEMORY_LIMIT,
    bytes::{BytesView, Charge},
};

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let crypto = lua.create_table()?;
    for (name, encrypt) in [("encrypt", true), ("decrypt", false)] {
        crypto.set(
            name,
            lua.create_function(move |lua, (algorithm, options): (Value, Table)| {
                crypt(lua, algorithm, options, encrypt)
            })?,
        )?;
    }
    crypto.set(
        "digest",
        lua.create_function(|lua, (algorithm, data): (Value, Value)| {
            let algorithm = digest_algorithm(algorithm)?;
            let data = digest_input(lua, data, "digest input")?;
            let output = match algorithm {
                DigestAlgorithm::Sha256 => lua.create_string(Sha256::digest(data.as_bytes())),
                DigestAlgorithm::Sha512 => lua.create_string(Sha512::digest(data.as_bytes())),
                DigestAlgorithm::Sm3 => lua.create_string(Sm3::digest(data.as_bytes())),
            }?;
            BytesView::string(lua, output)
        })?,
    )?;
    crypto.set(
        "hmac",
        lua.create_function(|lua, (algorithm, options): (Value, Table)| {
            let algorithm = digest_algorithm(algorithm)?;
            let key = digest_input(lua, options.raw_get("key")?, "HMAC key")?;
            let data = digest_input(lua, options.raw_get("data")?, "HMAC input")?;
            let output = match algorithm {
                DigestAlgorithm::Sha256 => lua.create_string(hmac_bytes::<Hmac<Sha256>>(
                    &key.as_bytes(),
                    &data.as_bytes(),
                )?),
                DigestAlgorithm::Sha512 => lua.create_string(hmac_bytes::<Hmac<Sha512>>(
                    &key.as_bytes(),
                    &data.as_bytes(),
                )?),
                DigestAlgorithm::Sm3 => {
                    lua.create_string(hmac_bytes::<Hmac<Sm3>>(&key.as_bytes(), &data.as_bytes())?)
                }
            }?;
            BytesView::string(lua, output)
        })?,
    )?;
    lua.globals().set(
        "crypto",
        ReadOnlyModule {
            functions: crypto,
            name: "crypto",
        },
    )?;

    let hex = lua.create_table()?;
    hex.set(
        "encode",
        lua.create_function(|lua, data: Value| {
            let input = BytesView::input(lua, data)?;
            limit(input.len, "Hex input")?;
            let output_len = input.len * 2;
            limit(output_len, "Hex output")?;
            charge_work(lua, input.len)?;
            let input = input.to_string(lua)?;
            let _charge = Charge::new(lua, output_len)?;
            lua.create_string(hex::encode(input.as_bytes()))
        })?,
    )?;
    hex.set(
        "decode",
        lua.create_function(|lua, text: Value| {
            let Value::String(text) = text else {
                return Err(LuaError::runtime("hex.decode requires a Hex string"));
            };
            let text = text.as_bytes();
            limit(text.len(), "Hex input")?;
            if text.len() % 2 != 0 {
                return Err(LuaError::runtime("Hex input must have an even length"));
            }
            charge_work(lua, text.len())?;
            let _charge = Charge::new(lua, text.len() / 2)?;
            let decoded = hex::decode(&text).map_err(|_| LuaError::runtime("invalid Hex input"))?;
            BytesView::string(lua, lua.create_string(decoded)?)
        })?,
    )?;
    lua.globals().set(
        "hex",
        ReadOnlyModule {
            functions: hex,
            name: "hex",
        },
    )
}

// Userdata prevents rawset from shadowing shared functions in reusable row environments.
struct ReadOnlyModule {
    functions: Table,
    name: &'static str,
}
impl UserData for ReadOnlyModule {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |_, this, key: Value| {
            this.functions.raw_get::<Value>(key)
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |_, this, (_key, _value): (Value, Value)| {
                Err::<(), _>(LuaError::runtime(format!(
                    "attempt to modify read-only {} module",
                    this.name
                )))
            },
        );
    }
}

fn limit(size: usize, label: &str) -> mlua::Result<()> {
    if size > MEMORY_LIMIT {
        return Err(LuaError::runtime(format!(
            "{label} exceeds the 16 MiB limit"
        )));
    }
    Ok(())
}

fn charge_work(lua: &Lua, size: usize) -> mlua::Result<()> {
    if lua
        .app_data_ref::<InstructionCounter>()
        .expect("instruction counter")
        .add(size.div_ceil(1024).max(1) as u32)
        > INSTRUCTION_LIMIT
    {
        return Err(LuaError::runtime("crypto/Hex work limit exceeded"));
    }
    Ok(())
}

enum DigestAlgorithm {
    Sha256,
    Sha512,
    Sm3,
}

fn digest_algorithm(value: Value) -> mlua::Result<DigestAlgorithm> {
    if let Value::String(name) = value {
        match name.as_bytes().as_ref() {
            b"sha256" => return Ok(DigestAlgorithm::Sha256),
            b"sha512" => return Ok(DigestAlgorithm::Sha512),
            b"sm3" => return Ok(DigestAlgorithm::Sm3),
            _ => {}
        }
    }
    Err(LuaError::runtime(
        "crypto digest algorithm must be 'sha256', 'sha512' or 'sm3'",
    ))
}

fn digest_input(lua: &Lua, value: Value, label: &str) -> mlua::Result<LuaString> {
    match value {
        Value::String(data) => {
            limit(data.as_bytes().len(), label)?;
            charge_work(lua, data.as_bytes().len())?;
            Ok(data)
        }
        value => {
            let data = BytesView::input(lua, value)?;
            limit(data.len, label)?;
            charge_work(lua, data.len)?;
            data.to_string(lua)
        }
    }
}

fn hmac_bytes<M: Mac + KeyInit>(key: &[u8], data: &[u8]) -> mlua::Result<hmac::digest::Output<M>> {
    let mut mac =
        <M as Mac>::new_from_slice(key).map_err(|_| LuaError::runtime("invalid HMAC key"))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes())
}

fn crypt(lua: &Lua, algorithm: Value, options: Table, encrypt: bool) -> mlua::Result<BytesView> {
    let Value::String(algorithm) = algorithm else {
        return Err(LuaError::runtime("crypto algorithm must be a string"));
    };
    let algorithm = algorithm.to_str()?;
    let key_len = match algorithm.as_ref() {
        "aes-128-cbc" | "aes-128-ecb" | "sm4-cbc" | "sm4-ecb" => 16,
        "aes-192-cbc" | "aes-192-ecb" => 24,
        "aes-256-cbc" | "aes-256-ecb" => 32,
        _ => return Err(LuaError::runtime("unsupported crypto algorithm")),
    };
    match options.raw_get::<Value>("padding")? {
        Value::String(value) if value.as_bytes().as_ref() == b"pkcs7" => {}
        _ => {
            return Err(LuaError::runtime(
                "crypto padding is required and must be 'pkcs7'",
            ));
        }
    }
    let key = BytesView::input(lua, options.raw_get("key")?)?;
    if key.len != key_len {
        return Err(LuaError::runtime(format!(
            "crypto key must be {key_len} bytes"
        )));
    }
    let mut key_bytes = [0; 32];
    key.read(0, &mut key_bytes[..key_len])?;

    let cbc = algorithm.ends_with("-cbc");
    let iv = options.raw_get::<Value>("iv")?;
    let mut iv_bytes = [0; 16];
    if cbc {
        let iv = BytesView::input(lua, iv)?;
        if iv.len != 16 {
            return Err(LuaError::runtime("CBC IV must be 16 bytes"));
        }
        iv.read(0, &mut iv_bytes)?;
    } else if !iv.is_nil() {
        return Err(LuaError::runtime("ECB does not accept an IV"));
    }
    let data = BytesView::input(lua, options.raw_get("data")?)?;
    limit(data.len, "crypto input")?;
    if !encrypt && (data.len == 0 || data.len % 16 != 0) {
        return Err(LuaError::runtime(
            "crypto ciphertext must be a nonempty multiple of 16 bytes",
        ));
    }
    let output_len = if encrypt {
        (data.len / 16 + 1) * 16
    } else {
        data.len
    };
    limit(output_len, "crypto output")?;
    charge_work(lua, output_len)?;
    let _charge = Charge::new(lua, output_len)?;
    let mut buffer = vec![0; output_len];
    data.read(0, &mut buffer[..data.len])?;
    let key = &key_bytes[..key_len];
    let iv = cbc.then_some(iv_bytes.as_slice());
    let len = match algorithm.as_ref() {
        "aes-128-cbc" | "aes-128-ecb" => {
            transform::<aes::Aes128>(key, iv, &mut buffer, data.len, encrypt)
        }
        "aes-192-cbc" | "aes-192-ecb" => {
            transform::<aes::Aes192>(key, iv, &mut buffer, data.len, encrypt)
        }
        "aes-256-cbc" | "aes-256-ecb" => {
            transform::<aes::Aes256>(key, iv, &mut buffer, data.len, encrypt)
        }
        "sm4-cbc" | "sm4-ecb" => transform::<sm4::Sm4>(key, iv, &mut buffer, data.len, encrypt),
        _ => unreachable!(),
    }?;
    BytesView::string(lua, lua.create_string(&buffer[..len])?)
}

fn transform<C>(
    key: &[u8],
    iv: Option<&[u8]>,
    buffer: &mut [u8],
    len: usize,
    encrypt: bool,
) -> mlua::Result<usize>
where
    C: BlockCipher + BlockEncryptMut + BlockDecryptMut + KeyInit + BlockSizeUser<BlockSize = U16>,
{
    let invalid_length = |_| LuaError::runtime("invalid crypto key or IV length");
    if encrypt {
        let output = match iv {
            Some(iv) => cbc::Encryptor::<C>::new_from_slices(key, iv)
                .map_err(invalid_length)?
                .encrypt_padded_mut::<Pkcs7>(buffer, len),
            None => ecb::Encryptor::<C>::new_from_slice(key)
                .map_err(invalid_length)?
                .encrypt_padded_mut::<Pkcs7>(buffer, len),
        }
        .map_err(|_| LuaError::runtime("crypto PKCS7 encryption failed"))?;
        Ok(output.len())
    } else {
        let output = match iv {
            Some(iv) => cbc::Decryptor::<C>::new_from_slices(key, iv)
                .map_err(invalid_length)?
                .decrypt_padded_mut::<Pkcs7>(buffer),
            None => ecb::Decryptor::<C>::new_from_slice(key)
                .map_err(invalid_length)?
                .decrypt_padded_mut::<Pkcs7>(buffer),
        }
        .map_err(|_| LuaError::runtime("invalid crypto PKCS7 padding"))?;
        Ok(output.len())
    }
}
