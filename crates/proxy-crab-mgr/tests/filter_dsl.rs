use proxy_crab_mgr::{MitmManager, ProxyCrabManager, dto::*};
use proxy_crab_mitm::{ProxyCrab, log_buffer::LogBuffer, model::*, storage::CaptureStore};
use std::sync::Arc;

struct Fixture {
    _dir: tempfile::TempDir,
    runtime: Arc<ProxyCrab>,
    manager: Arc<MitmManager>,
    sid: u64,
    first: u64,
    second: u64,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let runtime = ProxyCrab::open(dir.path(), Arc::new(LogBuffer::default())).unwrap();
        let session = runtime.create_session(NewSession::default()).unwrap();
        let store = CaptureStore::open(session.id, runtime.workspace().root()).unwrap();
        let request = |path: &str| RequestData {
            method: "POST".into(),
            uri: format!("https://example.com/{path}"),
            version: "HTTP/1.1".into(),
            headers: Default::default(),
            tags: Default::default(),
        };
        let first = store.begin("client", &request("first"), "request").unwrap();
        let second = store
            .begin("client", &request("second"), "request")
            .unwrap();
        let manager = MitmManager::new(runtime.clone());
        Self {
            _dir: dir,
            runtime,
            manager,
            sid: session.id,
            first,
            second,
        }
    }
    fn query(&self, input: &str) -> LogIdsRequest {
        LogIdsRequest {
            session_id: Some(self.sid),
            filter: Some(
                SessionFilter {
                    option: Some(FilterOption::Dsl),
                    input: input.into(),
                }
                .into(),
            ),
            ids: None,
            min_id: None,
            max_id: None,
            limit: None,
        }
    }
    async fn validate(&self, input: &str) -> ApplyFilterResult {
        self.manager
            .apply_filter(
                self.sid,
                ApplyFilterRequest {
                    filter: SessionFilter {
                        option: Some(FilterOption::Dsl),
                        input: input.into(),
                    },
                    dryrun: true,
                },
                true,
            )
            .await
            .unwrap()
    }
    fn script(&self, name: &str, content: &str) {
        self.runtime
            .workspace()
            .save_script(
                ScriptKind::Column,
                Script {
                    name: name.into(),
                    content: content.into(),
                },
                false,
            )
            .unwrap();
    }
}

#[tokio::test]
async fn apply_filter_shares_diagnostics_and_dryrun_never_mutates() {
    let f = Fixture::new();
    f.script("business/id", "error('must not execute during validation')");
    let before = f.runtime.session_view(f.sid).unwrap();
    let mut changes = f.manager.change_sender().subscribe();
    for local in [false, true] {
        for dryrun in [true, false] {
            for source in ["@uri('unterminated", "@uri(reg'[')", "#missing()"] {
                let result = f
                    .manager
                    .apply_filter(
                        f.sid,
                        ApplyFilterRequest {
                            filter: SessionFilter {
                                option: Some(FilterOption::Dsl),
                                input: source.into(),
                            },
                            dryrun,
                        },
                        !local,
                    )
                    .await
                    .unwrap();
                assert!(!result.diagnostics.is_empty());
                assert!(result.view.is_none());
                assert_eq!(f.runtime.session_view(f.sid).unwrap(), before);
            }
        }
    }
    for (pattern, valid) in [(r"(?i)^get$", true), (r"^(?!xxx).*$", true), ("(", false)] {
        let result = f
            .manager
            .apply_filter(
                f.sid,
                ApplyFilterRequest {
                    filter: SessionFilter {
                        option: Some(FilterOption::Column {
                            column: FilterColumn::Uri,
                            regex: true,
                        }),
                        input: pattern.into(),
                    },
                    dryrun: true,
                },
                true,
            )
            .await
            .unwrap();
        assert_eq!(result.diagnostics.is_empty(), valid);
        assert!(result.view.is_none());
    }
    let filter = SessionFilter {
        option: Some(FilterOption::Dsl),
        input: "business/id(error)".into(),
    };
    for (dryrun, local) in [(true, false), (true, true), (false, true)] {
        let result = f
            .manager
            .apply_filter(
                f.sid,
                ApplyFilterRequest {
                    filter: filter.clone(),
                    dryrun,
                },
                !local,
            )
            .await
            .unwrap();
        assert!(result.diagnostics.is_empty());
        assert_eq!(result.references.len(), 1);
        assert!(result.view.is_none());
        assert_eq!(f.runtime.session_view(f.sid).unwrap(), before);
    }
    assert!(
        changes.try_recv().is_err(),
        "dryrun/local/invalid requests must not notify"
    );
    let result = f
        .manager
        .apply_filter(
            f.sid,
            ApplyFilterRequest {
                filter: filter.clone(),
                dryrun: false,
            },
            true,
        )
        .await
        .unwrap();
    assert!(result.diagnostics.is_empty());
    assert_eq!(result.view.unwrap().filter, filter);
    assert_eq!(f.runtime.session_view(f.sid).unwrap().filter, filter);
    assert!(changes.try_recv().is_ok());
}

#[tokio::test]
async fn structured_validation_checks_library_scoped_ids_and_partial_drafts() {
    let f = Fixture::new();
    f.script("business/id", "return nil");
    f.manager
        .create_filter_script(ScriptRequest {
            name: "business/id".into(),
            content: "return true".into(),
        })
        .await
        .unwrap();
    let source = "business/id(error) & #business/id() | missing('x') | #missing()";
    let result = f.validate(source).await;
    assert_eq!(result.references.len(), 4);
    assert_eq!(result.diagnostics.len(), 2);
    for diagnostic in &result.diagnostics {
        let marked = source
            .encode_utf16()
            .skip(diagnostic.start)
            .take(diagnostic.end - diagnostic.start)
            .collect::<Vec<_>>();
        assert_eq!(String::from_utf16(&marked).unwrap(), "missing");
    }
    let result = f.validate("#business/id(").await;
    assert_eq!(result.references.len(), 1);
    assert_eq!(result.diagnostics.len(), 1);
    assert!(result.diagnostics[0].message.contains("quoted string"));
}

#[tokio::test]
async fn numeric_fields_use_raw_capture_values_and_keep_api_shapes() {
    let f = Fixture::new();
    let millis = 1_796_128_571_000i64;
    let db = rusqlite::Connection::open(
        f.runtime
            .workspace()
            .root()
            .join(format!("sessions/{}/captures.db", f.sid)),
    )
    .unwrap();
    db.execute(
        "UPDATE captures SET created_at=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![millis, millis + 2, f.first as i64],
    )
    .unwrap();
    db.execute(
        "UPDATE captures SET created_at=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![millis + 1, millis + 3, f.second as i64],
    )
    .unwrap();
    for (source, expected) in [
        (format!("@id > {}", f.first), vec![f.second]),
        (
            "@created_at <= timestamp'2026-12-01 20:36:11 GMT+08:00'".into(),
            vec![f.first],
        ),
        (format!("@updated_at >= {}", millis + 3), vec![f.second]),
        (format!("@id=={} & @uri('first')", f.first), vec![f.first]),
    ] {
        let query = f.query(&source);
        assert_eq!(
            f.manager.log_ids(query).await.unwrap().matched_ids,
            expected,
            "{source}"
        );
        assert!(f.validate(&source).await.diagnostics.is_empty());
    }
    let filter = SessionFilter {
        option: Some(FilterOption::Dsl),
        input: "@created_at <= timestamp'2026-12-01 20:36:11 GMT+08:00'".into(),
    };
    f.manager
        .replace_session_filter(f.sid, filter.clone())
        .await
        .unwrap();
    assert_eq!(f.runtime.session_view(f.sid).unwrap().filter, filter);
}

#[tokio::test]
async fn dsl_queries_are_read_only_and_preserve_old_types() {
    let f = Fixture::new();
    let before = f.runtime.session_view(f.sid).unwrap();
    let result = f
        .manager
        .log_ids(f.query("@method(ext'POST') & @uri('first') & @code(ext'...')"))
        .await
        .unwrap();
    assert_eq!(result.matched_ids, [f.first]);
    assert_eq!(f.runtime.session_view(f.sid).unwrap(), before);
    let result = f.manager.log_ids(f.query(" \n ")).await.unwrap();
    assert_eq!(result.matched_ids.len(), 2);
    let mut explicit = f.query("@uri('second')");
    explicit.ids = Some(vec![f.first, f.second]);
    assert_eq!(
        f.manager.log_ids(explicit).await.unwrap().matched_ids,
        [f.second]
    );
    let mut legacy = f.query("");
    legacy.filter = Some(
        SessionFilter {
            option: Some(FilterOption::Column {
                column: FilterColumn::Uri,
                regex: false,
            }),
            input: "first".into(),
        }
        .into(),
    );
    assert_eq!(
        f.manager.log_ids(legacy).await.unwrap().matched_ids,
        [f.first]
    );
}

#[tokio::test]
async fn sql_range_queries_match_explicit_id_evaluation_and_pagination() {
    let f = Fixture::new();
    f.script("path", "return entry.req.uri.path");
    let mut db = rusqlite::Connection::open(
        f.runtime
            .workspace()
            .root()
            .join(format!("sessions/{}/captures.db", f.sid)),
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    for id in 3..=1302i64 {
        tx.execute("INSERT INTO captures (id,source,method,uri,req_version,req_headers,resp_status,outcome,stage,created_at,updated_at) VALUES (?1,'client',?2,?3,'HTTP/1.1','{}',?4,'success','completed',?1,?1)", rusqlite::params![
            id,
            if id % 3 == 0 { "POST" } else { "GET" },
            if id % 7 == 0 { "https://example.com/needle" } else { "https://example.com/other" },
            if id % 5 == 0 { Some(504) } else if id % 11 == 0 { None } else { Some(200) },
        ]).unwrap();
    }
    tx.commit().unwrap();
    let before = f.runtime.session_view(f.sid).unwrap();
    let large = std::iter::repeat_n("@method(ext'POST')", 129)
        .collect::<Vec<_>>()
        .join(" & ");
    for source in [
        "@code(ext'504')",
        "!@code(ext'504')",
        "@code(ext'...')",
        "@code(ext'0504')",
        "@method(ext'POST') & @code(ext'200')",
        "@uri('needle') & @method(reg'^POST$')",
        "(@code(ext'504') & path(ext'/needle')) | (@method(ext'GET') & path(ext'/other'))",
        "!(@code(ext'504') | path(ext'/needle'))",
        "@updated_at < 9223372036854775808",
        "@uri('needle') | path(ext'/other')",
        large.as_str(),
    ] {
        for (min, max) in [
            (None, None),
            (Some(10), None),
            (None, Some(1290)),
            (Some(10), Some(1290)),
        ] {
            let ids = (1..=1302u64)
                .filter(|id| min.is_none_or(|m| *id > m) && max.is_none_or(|m| *id < m))
                .collect();
            let mut explicit = f.query(source);
            explicit.ids = Some(ids);
            let mut expected = f.manager.log_ids(explicit).await.unwrap().matched_ids;
            if min.is_some() && max.is_none() {
                expected.reverse()
            }
            for limit in [0, 1, 7, 600, 10_000] {
                let mut range = f.query(source);
                range.min_id = min;
                range.max_id = max;
                range.limit = Some(limit);
                let result = f.manager.log_ids(range).await.unwrap();
                assert_eq!(
                    result.matched_ids,
                    expected.iter().take(limit).copied().collect::<Vec<_>>(),
                    "{source}, {min:?}/{max:?}, limit={limit}"
                );
                assert!(result.in_progress_ids.is_empty());
            }
        }
    }
    assert!(
        f.manager
            .log_ids(f.query("@code(ext'abc') & #missing()"))
            .await
            .is_err()
    );
    assert!(
        f.manager
            .log_ids(f.query("@code(ext'abc') & @uri(reg'[')"))
            .await
            .is_err()
    );
    assert_eq!(f.runtime.session_view(f.sid).unwrap(), before);
}

#[tokio::test]
async fn column_errors_are_explicit_and_boolean_negation_is_ordinary() {
    let f = Fixture::new();
    f.script(
        "business/id",
        "if entry.req.uri.path == '/second' then error('failure') end\nreturn 'aaa'",
    );
    f.script("bad-syntax", "local =");
    f.script("empty", "return nil");
    for (source, ids) in [
        ("business/id(error)", vec![f.second]),
        ("business/id('aaa' & !error)", vec![f.first]),
        ("business/id(!'aaa')", vec![f.second]),
        ("business/id(!'aaa' & !error)", vec![]),
        ("bad-syntax(error)", vec![f.first, f.second]),
        ("empty(ext'' & !error)", vec![f.first, f.second]),
        ("empty(error)", vec![]),
    ] {
        let mut result = f
            .manager
            .log_ids(f.query(source))
            .await
            .unwrap()
            .matched_ids;
        result.sort_unstable();
        assert_eq!(result, ids, "{source}");
    }
}

#[tokio::test]
async fn top_level_filters_combine_with_columns_and_keep_script_libraries_distinct() {
    let f = Fixture::new();
    f.script("business/id", "return entry.req.uri.path");
    f.manager
        .create_filter_script(ScriptRequest {
            name: "business/id".into(),
            content: "return entry.req.uri.path == (...)".into(),
        })
        .await
        .unwrap();
    let source = "business/id(ext'/first') & #business/id('/first') | !#business/id('/first') & @uri('second')";
    let mut ids = f
        .manager
        .log_ids(f.query(source))
        .await
        .unwrap()
        .matched_ids;
    ids.sort_unstable();
    assert_eq!(ids, [f.first, f.second]);
    assert!(
        f.manager
            .session_view(Some(f.sid))
            .await
            .unwrap()
            .filter
            .option
            .is_none()
    );
    let filter = SessionFilter {
        option: Some(FilterOption::Dsl),
        input: source.into(),
    };
    f.manager
        .replace_session_filter(f.sid, filter.clone())
        .await
        .unwrap();
    for source in ["#missing()", "#business/id(error)"] {
        assert!(f.manager.log_ids(f.query(source)).await.is_err());
    }
    f.manager
        .delete_filter_script("business/id".into())
        .await
        .unwrap();
    assert!(
        f.runtime
            .session_view(f.sid)
            .unwrap()
            .filter
            .option
            .is_none()
    );
    assert!(f.runtime.script(ScriptKind::Column, "business/id").is_ok());
}

#[tokio::test]
async fn filter_failures_are_false_and_arguments_are_passed_verbatim() {
    let f = Fixture::new();
    for (name, content) in [
        ("syntax", "local ="),
        ("runtime", "error('fail')"),
        ("scalar", "return 'true'"),
        ("empty", "return (...) == ''"),
        ("argument", "return (...) == \"it's \\\"quoted\\\"\\nnext\""),
    ] {
        // Historical/external files can contain invalid Lua even though API writes validate it.
        f.runtime
            .workspace()
            .save_script(
                ScriptKind::Filter,
                Script {
                    name: name.into(),
                    content: content.into(),
                },
                false,
            )
            .unwrap();
    }
    for (source, matched) in [
        ("#syntax()", false),
        ("!#syntax()", true),
        ("#runtime()", false),
        ("!#runtime()", true),
        ("#scalar()", false),
        ("!#scalar()", true),
        ("#empty() & #empty('')", true),
        ("#argument(\"it's \\\"quoted\\\"\nnext\")", true),
    ] {
        let ids = f
            .manager
            .log_ids(f.query(source))
            .await
            .unwrap()
            .matched_ids;
        assert_eq!(ids.len(), if matched { 2 } else { 0 }, "{source}");
    }
}

#[tokio::test]
async fn dsl_persists_validates_and_cleans_deleted_script_references() {
    let f = Fixture::new();
    f.script("business/id", "return entry.req.uri.path");
    let filter = SessionFilter {
        option: Some(FilterOption::Dsl),
        input: "business/id(ext'/first')\n & @method(ext'POST')".into(),
    };
    let before = f.runtime.session_view(f.sid).unwrap();
    let saved = f
        .manager
        .replace_session_filter(f.sid, filter.clone())
        .await
        .unwrap();
    assert_eq!(saved.columns, before.columns);
    assert_eq!(saved.filter, filter);
    let raw: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            f.runtime
                .workspace()
                .root()
                .join(format!("sessions/{}/view.json", f.sid)),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(raw["filter"]["option"]["kind"], "dsl");
    assert_eq!(raw["filter"]["input"], filter.input);
    for source in ["@uri('x' | reg'[')", "@unknown('x')", "missing(error)"] {
        assert!(f.manager.log_ids(f.query(source)).await.is_err());
        assert!(
            f.manager
                .replace_session_filter(
                    f.sid,
                    SessionFilter {
                        option: Some(FilterOption::Dsl),
                        input: source.into()
                    }
                )
                .await
                .is_err()
        );
        assert_eq!(f.runtime.session_view(f.sid).unwrap().filter, filter);
    }
    f.manager
        .delete_column_script("business/id".into())
        .await
        .unwrap();
    assert_eq!(
        f.runtime.session_view(f.sid).unwrap().filter,
        SessionFilter::default()
    );
}
