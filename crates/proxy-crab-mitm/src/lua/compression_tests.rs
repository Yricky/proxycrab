use std::io::{Read, Write};

use super::{INSTRUCTION_LIMIT, InstructionCounter, MEMORY_LIMIT, bytes::Source, safe_lua};

fn compressed(data: &[u8], encoding: &str) -> Vec<u8> {
    let mut output = Vec::new();
    match encoding {
        "gzip" => {
            let mut encoder = flate2::write::GzEncoder::new(output, flate2::Compression::new(6));
            encoder.write_all(data).unwrap();
            output = encoder.finish().unwrap();
        }
        "deflate" => {
            let mut encoder = flate2::write::ZlibEncoder::new(output, flate2::Compression::new(6));
            encoder.write_all(data).unwrap();
            output = encoder.finish().unwrap();
        }
        "br" => {
            let mut encoder = brotli::CompressorWriter::new(&mut output, 4096, 5, 22);
            encoder.write_all(data).unwrap();
        }
        "zstd" => {
            let mut encoder = zstd::stream::Encoder::new(output, 3).unwrap();
            encoder.include_checksum(true).unwrap();
            encoder.write_all(data).unwrap();
            output = encoder.finish().unwrap();
        }
        _ => unreachable!(),
    }
    output
}

#[test]
fn compression_binary_roundtrips_and_empty_streams_return_independent_memory_views() {
    let (lua, _) = safe_lua().unwrap();
    lua.load(r#"
        for _, name in ipairs({'gzip','deflate','br','zstd'}) do
            for _, text in ipairs({'', string.char(0,255,128)..'abc', string.rep('payload',20000)}) do
                for _, data in ipairs({text, bytes.view(text)}) do
                    local encoded = compression.compress(data, ' '..string.upper(name)..'\t')
                    assert(type(encoded) == 'userdata' and #encoded > 0)
                    local result = compression.decompress(encoded, name)
                    assert(type(result) == 'userdata' and result:to_string() == text)
                    local again = compression.decompress(encoded:to_string(), name)
                    assert(again:to_string() == text)
                end
            end
            local input = bytes.view('!abc!'):sub(2,4)
            input[1] = 0
            local encoded = compression.compress(input,name)
            local result = compression.decompress(encoded,name)
            input[1] = 97
            encoded[1] = encoded[1] ~ 255
            assert(result:to_string() == string.char(0)..'bc')
            result[1] = 255
            assert(input:to_string() == 'abc')
            assert(not pcall(compression.decompress, '', name))
            assert(not pcall(compression.decompress, bytes.view(''), name))
        end
    "#).exec().unwrap();
}

#[test]
fn compression_accepts_external_streams_and_emits_standard_web_formats() {
    for name in ["gzip", "deflate", "br", "zstd"] {
        let (lua, _) = safe_lua().unwrap();
        let data = b"\0\xff\x80external data";
        lua.globals()
            .set("data", lua.create_string(data).unwrap())
            .unwrap();
        lua.globals()
            .set(
                "encoded",
                lua.create_string(compressed(data, name)).unwrap(),
            )
            .unwrap();
        lua.globals().set("name", name).unwrap();
        let output: mlua::LuaString = lua
            .load(
                r#"
            assert(compression.decompress(encoded,name):to_string() == data)
            return compression.compress(data,name):to_string()
        "#,
            )
            .eval()
            .unwrap();
        let bytes = output.as_bytes();
        let mut decoded = Vec::new();
        let mut reader: Box<dyn Read> = match name {
            "gzip" => Box::new(flate2::read::MultiGzDecoder::new(bytes.as_ref())),
            "deflate" => Box::new(flate2::read::ZlibDecoder::new(bytes.as_ref())),
            "br" => Box::new(brotli::Decompressor::new(bytes.as_ref(), 4096)),
            "zstd" => Box::new(zstd::stream::Decoder::new(bytes.as_ref()).unwrap()),
            _ => unreachable!(),
        };
        reader.read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, data);
    }
}

#[test]
fn compression_rejects_invalid_arguments_and_module_writes() {
    let (lua, _) = safe_lua().unwrap();
    lua.load(r#"
        assert(type(compression.compress) == 'function' and type(compression.decompress) == 'function')
        for _, method in ipairs({compression.compress,compression.decompress}) do
            assert(not pcall(method))
            assert(not pcall(method,'data'))
            for _, name in ipairs({'',' ','identity','compress','zip','gzip,br','gzip,','raw','gzip; br',42,false,{}}) do
                assert(not pcall(method,'data',name))
            end
            for _, name in ipairs({'gzip','deflate','br','zstd'}) do
                for _, data in ipairs({false,42,{},compression}) do
                    assert(not pcall(method,data,name))
                end
                assert(not pcall(method,nil,name))
            end
        end
        assert(not pcall(function() compression.compress = false end))
        assert(not pcall(rawset,compression,'decompress',false))
        assert(compression.missing == nil)
    "#).exec().unwrap();
}

#[test]
fn compression_rejects_every_truncated_prefix_and_trailing_garbage() {
    for name in ["gzip", "deflate", "br", "zstd"] {
        let encoded = compressed(b"\0\xffprefix and trailing validation", name);
        for end in 0..encoded.len() {
            let (lua, _) = safe_lua().unwrap();
            lua.globals()
                .set("encoded", lua.create_string(&encoded[..end]).unwrap())
                .unwrap();
            lua.globals().set("name", name).unwrap();
            lua.load("assert(not pcall(compression.decompress,encoded,name))")
                .exec()
                .unwrap_or_else(|e| panic!("{name} accepted prefix {end}: {e}"));
        }
        for garbage in [
            b"\0".as_slice(),
            b"garbage",
            &[0x1f, 0x8b],
            &[0x28, 0xb5, 0x2f, 0xfd],
        ] {
            let (lua, _) = safe_lua().unwrap();
            let mut invalid = encoded.clone();
            invalid.extend_from_slice(garbage);
            lua.globals()
                .set("encoded", lua.create_string(invalid).unwrap())
                .unwrap();
            lua.globals().set("name", name).unwrap();
            lua.load("assert(not pcall(compression.decompress,encoded,name))")
                .exec()
                .unwrap_or_else(|e| panic!("{name} accepted trailing {garbage:?}: {e}"));
        }
    }
    for name in ["gzip", "deflate", "zstd"] {
        let (lua, _) = safe_lua().unwrap();
        let mut encoded = compressed(b"checksum validation", name);
        *encoded.last_mut().unwrap() ^= 0xff;
        lua.globals()
            .set("encoded", lua.create_string(encoded).unwrap())
            .unwrap();
        lua.globals().set("name", name).unwrap();
        lua.load("assert(not pcall(compression.decompress,encoded,name))")
            .exec()
            .unwrap();
    }
}

#[test]
fn compression_decodes_concatenated_gzip_zstd_but_rejects_other_chains_and_raw_deflate() {
    for name in ["gzip", "deflate", "br", "zstd"] {
        let (lua, _) = safe_lua().unwrap();
        let mut encoded = compressed(b"first", name);
        encoded.extend(compressed(b"", name));
        encoded.extend(compressed(b"\0\xfflast", name));
        lua.globals()
            .set("encoded", lua.create_string(encoded).unwrap())
            .unwrap();
        lua.globals().set("name", name).unwrap();
        lua.load(if matches!(name, "gzip" | "zstd") {
            "assert(compression.decompress(encoded,name):to_string() == 'first'..string.char(0,255)..'last')"
        } else {
            "assert(not pcall(compression.decompress,encoded,name))"
        }).exec().unwrap();
    }
    let (lua, _) = safe_lua().unwrap();
    let mut raw = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
    raw.write_all(b"raw deflate is not HTTP deflate").unwrap();
    lua.globals()
        .set("raw", lua.create_string(raw.finish().unwrap()).unwrap())
        .unwrap();
    lua.load("assert(not pcall(compression.decompress,raw,'deflate'))")
        .exec()
        .unwrap();
}

#[test]
fn compression_streams_file_inputs_larger_than_the_sandbox_budget() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let block = [b'a'; 64 * 1024];
    for _ in 0..(MEMORY_LIMIT / block.len() + 16) {
        file.write_all(&block).unwrap();
    }
    let size = file.as_file().metadata().unwrap().len();
    let source = Source::file(file.path()).unwrap();
    for name in ["gzip", "deflate", "br", "zstd"] {
        let (lua, _) = safe_lua().unwrap();
        lua.globals()
            .set("data", source.view(&lua).unwrap())
            .unwrap();
        lua.globals().set("name", name).unwrap();
        lua.globals().set("size", size).unwrap();
        lua.load(
            r#"
            assert(#data == size)
            local result = compression.compress(data,name)
            assert(type(result) == 'userdata' and #result < 100000)
            assert(data[1] == 97 and data[#data] == 97)
        "#,
        )
        .exec()
        .unwrap();
    }
    // A large skippable frame exercises unrestricted compressed input as well.
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&0x184D2A50u32.to_le_bytes()).unwrap();
    file.write_all(&(size as u32).to_le_bytes()).unwrap();
    for _ in 0..(MEMORY_LIMIT / block.len() + 16) {
        file.write_all(&block).unwrap();
    }
    file.write_all(&compressed(b"decoded", "zstd")).unwrap();
    let (lua, _) = safe_lua().unwrap();
    lua.globals()
        .set(
            "data",
            Source::file(file.path()).unwrap().view(&lua).unwrap(),
        )
        .unwrap();
    lua.load("assert(compression.decompress(data,'zstd'):to_string() == 'decoded')")
        .exec()
        .unwrap();
}

#[test]
fn compression_large_incompressible_input_cannot_evade_output_memory_limits() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let mut block = [0; 64 * 1024];
    for _ in 0..(MEMORY_LIMIT / block.len() + 16) {
        getrandom::fill(&mut block).unwrap();
        file.write_all(&block).unwrap();
    }
    for name in ["gzip", "deflate", "br", "zstd"] {
        let (lua, _) = safe_lua().unwrap();
        lua.globals()
            .set(
                "data",
                Source::file(file.path()).unwrap().view(&lua).unwrap(),
            )
            .unwrap();
        lua.globals().set("name", name).unwrap();
        lua.load(
            r#"
            local ok, err = pcall(compression.compress,data,name)
            assert(not ok and tostring(err):find('memory',1,true), tostring(err))
        "#,
        )
        .exec()
        .unwrap();
    }
}

#[test]
fn compression_skill_fixture_reads_raw_body_without_mutation_or_double_decoding() {
    use super::{
        CaptureBodyAccess, CaptureOutcome, ColumnEvaluator, FilterEvaluator, ResponseData,
    };
    use crate::storage::{BodySource, BodySourceData};

    let fixture = include_str!("../../../../skills/proxycrab/evals/fixtures/test-compression.lua");
    let evaluator = ColumnEvaluator::new(fixture, "compression").unwrap();
    let mut entry = super::tests::entry();
    entry.request.uri = "https://example.com/proxycrab-skill-eval/compression".into();
    entry.response = Some(ResponseData {
        status: 200,
        version: "HTTP/1.1".into(),
        headers: Default::default(),
    });
    entry.outcome = CaptureOutcome::Success;
    let encoded = compressed(b"\0\xff\x80abc", "gzip");
    let raw = encoded.clone();
    let access = CaptureBodyAccess::new(move |_| {
        Ok(Some(BodySource {
            stored_size: encoded.len() as u64,
            data: BodySourceData::Bytes(encoded.clone()),
            path: None,
            content_type: Some("application/octet-stream".into()),
            content_encodings: vec!["gzip".into()],
        }))
    });
    for _ in 0..2 {
        assert_eq!(
            evaluator
                .evaluate_with_bodies(&entry, access.clone())
                .unwrap(),
            "00ff80616263"
        );
    }
    let filter = FilterEvaluator::new(
        &fixture.replace(
            "return hex.encode(decoded)",
            "return hex.encode(decoded) == '00ff80616263'",
        ),
        "compression",
    )
    .unwrap();
    assert!(
        filter
            .evaluate_with_bodies("", &entry, access.clone())
            .unwrap()
    );
    assert_eq!(
        evaluator
            .evaluate_with_bodies(&entry, CaptureBodyAccess::unavailable())
            .unwrap(),
        ""
    );
    assert_eq!(
        access
            .encoded_bytes_source(crate::storage::BodySide::Response, Some(&[]))
            .unwrap()
            .unwrap()
            .data()
            .read_all()
            .unwrap(),
        raw
    );
}

#[test]
fn compression_output_obeys_shared_memory_and_work_budgets_and_releases_failed_results() {
    for name in ["gzip", "deflate", "br", "zstd"] {
        let (lua, _) = safe_lua().unwrap();
        let encoded = compressed(&vec![b'a'; MEMORY_LIMIT + 1], name);
        lua.globals()
            .set("encoded", lua.create_string(encoded).unwrap())
            .unwrap();
        lua.globals().set("name", name).unwrap();
        lua.load(r#"
            local ok, err = pcall(compression.decompress,encoded,name)
            assert(not ok and tostring(err):find('memory',1,true), tostring(err))
            collectgarbage('collect')
            assert(compression.decompress(compression.compress('retry',name),name):to_string() == 'retry')
        "#).exec().unwrap();
    }
    let (lua, _) = safe_lua().unwrap();
    let encoded = compressed(&vec![b'a'; 10 * 1024 * 1024], "gzip");
    lua.globals()
        .set("encoded", lua.create_string(&encoded).unwrap())
        .unwrap();
    lua.load(
        r#"
        local result = compression.decompress(encoded,'gzip')
        assert(#result == 10*1024*1024 and result[1] == 97 and result[#result] == 97)
    "#,
    )
    .exec()
    .unwrap();
    // Use a fresh sandbox: userdata finalizers may retain strings for another GC cycle.
    let (lua, _) = safe_lua().unwrap();
    lua.globals()
        .set("encoded", lua.create_string(encoded).unwrap())
        .unwrap();
    lua.load(
        r#"
        -- string.rep also needs a temporary buffer: keep its own peak below 16 MiB.
        local occupied = string.rep('x',6*1024*1024)
        local ok, err = pcall(compression.decompress,encoded,'gzip')
        assert(not ok and tostring(err):find('memory',1,true), tostring(err))
        assert(#occupied == 6*1024*1024)
    "#,
    )
    .exec()
    .unwrap();
    let (lua, _) = safe_lua().unwrap();
    lua.app_data_ref::<InstructionCounter>()
        .unwrap()
        .add(INSTRUCTION_LIMIT);
    let err = lua
        .load("compression.compress('data','gzip')")
        .exec()
        .unwrap_err();
    assert!(err.to_string().contains("work limit"), "{err}");
}
