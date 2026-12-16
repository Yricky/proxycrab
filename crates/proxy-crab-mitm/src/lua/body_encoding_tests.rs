use std::io::Write;

use super::*;
use flate2::{
    Compression,
    write::{GzEncoder, ZlibEncoder},
};

fn compressed(data: &[u8], encoding: &str) -> Vec<u8> {
    match encoding {
        "gzip" => {
            let mut out = GzEncoder::new(Vec::new(), Compression::default());
            out.write_all(data).unwrap();
            out.finish().unwrap()
        }
        "deflate" => {
            let mut out = ZlibEncoder::new(Vec::new(), Compression::default());
            out.write_all(data).unwrap();
            out.finish().unwrap()
        }
        "br" => {
            let mut out = Vec::new();
            {
                let mut writer = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
                writer.write_all(data).unwrap();
            }
            out
        }
        "zstd" => zstd::stream::encode_all(data, 1).unwrap(),
        _ => data.to_vec(),
    }
}

fn source(data: Vec<u8>, encodings: Vec<String>) -> BodySource {
    BodySource {
        stored_size: data.len() as u64,
        data: BodySourceData::Bytes(data),
        path: None,
        content_type: Some("application/json".into()),
        content_encodings: encodings,
    }
}

#[test]
fn body_encoding_readonly_getters_override_headers_without_polluting_default_caches() {
    for encoding in ["gzip", "br", "deflate", "zstd", "identity"] {
        let raw = compressed(br#"{"ok":true}"#, encoding);
        let (lua, _) = safe_lua().unwrap();
        lua.globals()
            .set("raw", lua.create_string(&raw).unwrap())
            .unwrap();
        lua.globals().set("encoding", encoding).unwrap();
        let original = source(raw, vec![encoding.into()]);
        let access = CaptureBodyAccess::new(move |_| Ok(Some(original.clone())));
        lua.globals()
            .set(
                "body",
                ReadBody {
                    access,
                    side: BodySide::Response,
                },
            )
            .unwrap();
        lua.load(
            r#"
            assert(body:as_bytes(''):to_string() == raw)
            assert(body:as_bytes('identity'):to_string() == raw)
            assert(body:as_string(encoding) == '{"ok":true}')
            assert(body:as_json(encoding).ok == true)
            assert(body:as_bytes(encoding):to_string() == '{"ok":true}')
            assert(body:as_string() == '{"ok":true}')
            assert(body:as_json(nil).ok == true)
            assert(body:as_bytes(''):to_string() == raw)
            assert(body:as_bytes():to_string() == '{"ok":true}')
        "#,
        )
        .exec()
        .unwrap();
    }
}

#[test]
fn body_encoding_chains_types_and_invalid_values_are_strict() {
    let raw = compressed(&compressed(br#"{"ok":true}"#, "gzip"), "deflate");
    let original = source(raw.clone(), vec!["gzip".into(), "deflate".into()]);
    let (lua, _) = safe_lua().unwrap();
    lua.globals()
        .set("raw", lua.create_string(raw).unwrap())
        .unwrap();
    lua.globals()
        .set(
            "body",
            ReadBody {
                access: CaptureBodyAccess::new(move |_| Ok(Some(original.clone()))),
                side: BodySide::Request,
            },
        )
        .unwrap();
    lua.load(r#"
        assert(body:as_json(' GZIP , DeFlAtE ').ok)
        assert(body:as_bytes(''):to_string() == raw)
        for _, method in ipairs({'as_bytes','as_string','as_json'}) do
            for _, value in ipairs({' ', '\t', 'unknown', 'gzip,', ',gzip', 'gzip,,br', 'gzip; br', 42, false, {}}) do
                assert(not pcall(body[method],body,value), method)
            end
        end
        assert(not pcall(body.as_bytes,body,'gzip'))
        assert(body:as_string('gzip') == nil and body:as_json('gzip') == nil)
        assert(body:as_json().ok)
    "#).exec().unwrap();
    for encodings in [vec!["unknown".into()], vec!["gzip".into(), "".into()]] {
        let original = source(b"plain".to_vec(), encodings);
        lua.globals()
            .set(
                "body",
                ReadBody {
                    access: CaptureBodyAccess::new(move |_| Ok(Some(original.clone()))),
                    side: BodySide::Request,
                },
            )
            .unwrap();
        lua.load(
            r#"
            assert(not pcall(body.as_bytes,body))
            assert(not pcall(body.as_string,body))
            assert(not pcall(body.as_json,body))
            assert(body:as_bytes(''):to_string() == 'plain')
        "#,
        )
        .exec()
        .unwrap();
    }
}

#[test]
fn body_encoding_interceptor_string_and_asset_replacements_share_override_rules() {
    let dir = tempfile::tempdir().unwrap();
    let assets = AssetStore::open(dir.path()).unwrap();
    let raw = compressed(br#"{"ok":true}"#, "gzip");
    let asset = assets.create_generated(|out| out.write_all(&raw)).unwrap();
    let request = super::tests::entry().request;
    let state = SharedInterceptorState::new_request(
        request.method.clone(),
        request.uri.clone(),
        HeaderValues::from([
            ("content-type".into(), vec!["application/json".into()]),
            ("content-encoding".into(), vec!["gzip".into()]),
        ]),
        Default::default(),
    );
    state.set_body(Some(BodyReplacement::Asset(asset)));
    let journal = ModificationJournal::for_current_request(&request, &state);
    let (lua, _) = safe_lua().unwrap();
    lua.globals()
        .set("raw", lua.create_string(raw).unwrap())
        .unwrap();
    lua.globals()
        .set(
            "body",
            MutableBody {
                state: state.clone(),
                journal,
            },
        )
        .unwrap();
    lua.load(
        r#"
        assert(body:as_bytes(''):to_string() == raw)
        assert(body:as_json('gzip').ok)
        assert(body:as_json().ok)
        assert(body:as_bytes(''):to_string() == raw)
        assert(not pcall(body.as_bytes,body,'unknown'))
    "#,
    )
    .exec()
    .unwrap();
    state.set_body(Some(BodyReplacement::String("{\"ok\":true}".into())));
    lua.load(
        r#"
        assert(body:as_string('') == '{"ok":true}' and body:as_json('').ok)
        assert(body:as_bytes(''):to_string() == '{"ok":true}')
        assert(body:as_string('gzip') == nil)
        assert(not pcall(body.as_bytes,body,'gzip'))
    "#,
    )
    .exec()
    .unwrap();
    assert_eq!(
        state.headers().get("content-encoding").unwrap(),
        &vec!["gzip".to_string()]
    );
    state.headers.lock().unwrap().remove("content-encoding");
    lua.load("assert(body:as_json().ok)").exec().unwrap();
}

#[test]
fn body_encoding_redaction_overrides_preserve_headers_and_original_data() {
    for encoding in ["", "gzip"] {
        let raw = compressed(br#"{"ok":true}"#, "gzip");
        let original = source(raw.clone(), vec!["gzip".into()]);
        let mut summary = super::tests::entry();
        summary.outcome = CaptureOutcome::Success;
        summary
            .request
            .headers
            .insert("content-encoding".into(), vec!["gzip".into()]);
        let script = format!(
            r#"if req.body then
            local data = req.body:as_bytes('{encoding}')
            assert(#data > 0)
            if '{encoding}' == 'gzip' then
                assert(data:to_string() == '{{"ok":true}}')
                assert(req.body:as_json('gzip').ok)
            else assert(data[1] == 31 and data[2] == 139) end
        end"#
        );
        let evaluator = redaction::RedactionEvaluator::new(&script, "encoding").unwrap();
        let view = redaction::RedactedCapture::new(evaluator, "logs/views", summary, move |_| {
            Ok(Some(original.clone()))
        })
        .unwrap();
        let output = view.body_source(BodySide::Request).unwrap().unwrap();
        assert_eq!(output.data.read_all().unwrap(), raw);
        assert_eq!(output.content_encodings, vec!["gzip"]);
        assert_eq!(
            view.summary()
                .request
                .headers
                .get("content-encoding")
                .unwrap(),
            &vec!["gzip".to_string()]
        );
        view.ensure_success().unwrap();
    }
    let original = source(b"not gzip".to_vec(), vec![]);
    let evaluator = redaction::RedactionEvaluator::new(
        "if req.body then pcall(function() req.body:as_bytes('gzip') end) end",
        "encoding",
    )
    .unwrap();
    let mut summary = super::tests::entry();
    summary.outcome = CaptureOutcome::Success;
    let view = redaction::RedactedCapture::new(evaluator, "logs/views", summary, move |_| {
        Ok(Some(original.clone()))
    })
    .unwrap();
    assert!(view.body_source(BodySide::Request).is_err());
    assert!(view.ensure_success().is_err());
}

#[test]
fn body_encoding_redaction_explicit_reads_freeze_original_file_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("body");
    std::fs::write(&path, b"first").unwrap();
    let mut summary = super::tests::entry();
    summary.outcome = CaptureOutcome::Success;
    summary.response = Some(ResponseData {
        status: 200,
        version: "HTTP/1.1".into(),
        headers: Default::default(),
    });
    let file = path.clone();
    let evaluator = redaction::RedactionEvaluator::new(
        "if req.body then assert(req.body:as_bytes(''):to_string() == 'first'); assert(req.body:as_string('') == 'first') end", "encoding").unwrap();
    let view = redaction::RedactedCapture::new(evaluator, "logs/views", summary, move |side| {
        Ok((side == BodySide::Request).then(|| BodySource {
            data: BodySourceData::File(file.clone()),
            path: None,
            stored_size: 5,
            content_type: Some("text/plain".into()),
            content_encodings: vec![],
        }))
    })
    .unwrap();
    view.body_source(BodySide::Request).unwrap();
    std::fs::write(path, b"first and later secret").unwrap();
    view.body_source(BodySide::Response).unwrap();
    assert_eq!(
        view.body_source(BodySide::Request)
            .unwrap()
            .unwrap()
            .data
            .read_all()
            .unwrap(),
        b"first"
    );
}

#[test]
fn body_encoding_skill_fixture_hashes_raw_capture_bytes() {
    use sha2::Digest as _;
    let raw = compressed(br#"{"ok":true}"#, "gzip");
    let expected = hex::encode(sha2::Sha256::digest(&raw));
    let original = source(raw, vec!["gzip".into()]);
    let access = CaptureBodyAccess::new(move |_| Ok(Some(original.clone())));
    let mut entry = super::tests::entry();
    entry.outcome = CaptureOutcome::Success;
    entry.request.uri = "https://example.com/proxycrab-skill-eval/encoding".into();
    entry.response = Some(ResponseData {
        status: 200,
        version: "HTTP/1.1".into(),
        headers: Default::default(),
    });
    let column = ColumnEvaluator::new(
        include_str!("../../../../skills/proxycrab/evals/fixtures/test-body-encoding.lua"),
        "encoding",
    )
    .unwrap();
    for _ in 0..2 {
        assert_eq!(
            column.evaluate_with_bodies(&entry, access.clone()).unwrap(),
            expected
        );
    }
    let filter =
        FilterEvaluator::new("return entry.resp.body:as_json('gzip').ok", "encoding").unwrap();
    assert!(filter.evaluate_with_bodies("", &entry, access).unwrap());
}

#[test]
fn body_encoding_argument_parsing_obeys_native_memory_and_work_budgets() {
    for (expression, error) in [
        ("string.rep('identity,',100000)..'identity'", "work limit"),
        ("string.rep(' ',5*1024*1024)..'identity'", "memory budget"),
    ] {
        let (lua, _) = safe_lua().unwrap();
        lua.globals()
            .set(
                "body",
                ReadBody {
                    access: CaptureBodyAccess::unavailable(),
                    side: BodySide::Request,
                },
            )
            .unwrap();
        let result = lua.load(format!("body:as_bytes({expression})")).exec();
        assert!(result.unwrap_err().to_string().contains(error));
    }
}

#[test]
fn body_encoding_raw_reads_keep_text_utf8_json_and_unavailability_rules() {
    let (lua, _) = safe_lua().unwrap();
    let mut original = source(vec![0, 255], vec!["gzip".into()]);
    original.content_type = Some("application/octet-stream".into());
    lua.globals()
        .set(
            "body",
            ReadBody {
                access: CaptureBodyAccess::new(move |_| Ok(Some(original.clone()))),
                side: BodySide::Request,
            },
        )
        .unwrap();
    lua.load(
        r#"
        assert(#body:as_bytes('') == 2)
        assert(body:as_string('') == nil and body:as_json('') == nil)
    "#,
    )
    .exec()
    .unwrap();
    lua.globals()
        .set(
            "body",
            ReadBody {
                access: CaptureBodyAccess::unavailable(),
                side: BodySide::Response,
            },
        )
        .unwrap();
    lua.load(
        r#"
        assert(body:as_bytes('') == nil and body:as_string('') == nil and body:as_json('') == nil)
        assert(not pcall(body.as_bytes,body,false))
    "#,
    )
    .exec()
    .unwrap();
}
