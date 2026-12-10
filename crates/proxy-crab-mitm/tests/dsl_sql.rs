use proxy_crab_mitm::{
    dsl::{DslQuery, NumericColumn},
    model::FilterColumn,
};
use rusqlite::{Connection, params, types::Value};

struct Row {
    id: i64,
    time: i64,
    code: Option<u16>,
    method: &'static str,
    uri: &'static str,
}

fn matches(query: &DslQuery, row: &Row) -> bool {
    query.matches(
        |column| {
            Some(match column {
                FilterColumn::Method => row.method.into(),
                FilterColumn::Uri => row.uri.into(),
                FilterColumn::Code => row.code.map_or("...".into(), |n| n.to_string()),
                FilterColumn::Source => "client".into(),
                FilterColumn::Stage => "request".into(),
                FilterColumn::Script { .. } => return None,
            })
        },
        |_, _| row.method == "POST",
        |column| match column {
            NumericColumn::Id => row.id as u64,
            NumericColumn::CreatedAt | NumericColumn::UpdatedAt => row.time as u64,
        },
    )
}

#[test]
fn sql_and_residual_match_original_dsl() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE captures (row_id INTEGER PRIMARY KEY, id INTEGER, created_at INTEGER, updated_at INTEGER, resp_status INTEGER, method TEXT, uri TEXT, source TEXT, stage TEXT)").unwrap();
    let rows = [
        Row {
            id: 1,
            time: 0,
            code: None,
            method: "GET",
            uri: "https://example.com/api",
        },
        Row {
            id: 2,
            time: 1,
            code: Some(504),
            method: "POST",
            uri: "https://example.com/other",
        },
        Row {
            id: 3,
            time: i64::MAX,
            code: Some(200),
            method: "post",
            uri: "Aa%_",
        },
        Row {
            id: i64::MAX,
            time: i64::MIN,
            code: Some(0),
            method: "P\0OST",
            uri: "a\0b",
        },
        Row {
            id: i64::MIN,
            time: -1,
            code: Some(65535),
            method: "POST",
            uri: "你好' OR 1=1 --",
        },
        Row {
            id: -1,
            time: 100,
            code: Some(502),
            method: "GET",
            uri: "",
        },
    ];
    for (i, row) in rows.iter().enumerate() {
        db.execute(
            "INSERT INTO captures VALUES (?1,?2,?3,?3,?4,?5,?6,'client','request')",
            params![i as i64, row.id, row.time, row.code, row.method, row.uri],
        )
        .unwrap();
    }
    let mut sources = vec![
        "@code(ext'...')",
        "!@code(ext'504')",
        "@code(ext'0504')",
        "@code(ext'+504')",
        "@code(ext'abc')",
        "@code(ext'65535')",
        "@code(ext'65536')",
        "@code(ext'0')",
        "@code(!ext'504' & !ext'...')",
        "@source(ext'client') & @stage('req')",
        "@source(!ext'client')",
        "@code('50')",
        "@code(error)",
        "@code(!error)",
        "@method(ext'P\0OST')",
        "@uri('a\0b')",
        "@uri('%_')",
        "@uri(ext\"你好' OR 1=1 --\")",
        "@uri('')",
        "@method(ext'POST') & #check()",
        "@method(ext'POST') & custom(!error)",
        "!(@method(ext'POST') & #check())",
        "!(@method(ext'POST') | #check())",
        "(@code(ext'504') & #a()) | (@method(ext'GET') & #b())",
        "@code(ext'504' | reg'^20') & @method(ext'POST')",
        "@code(!ext'504' & !reg'^20')",
        "!@code(ext'504' & reg'^20')",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    let atoms = [
        "@method(ext'POST')",
        "@uri('api')",
        "@uri(reg'api')",
        "#check()",
        "custom(error)",
    ];
    for a in atoms {
        for b in atoms {
            for op in ["&", "|"] {
                for prefix in ["", "!"] {
                    sources.push(format!("{prefix}({a} {op} {b})"));
                }
            }
        }
    }
    for column in ["@id", "@created_at", "@updated_at"] {
        for value in [0u64, 1, 100, i64::MAX as u64, 1u64 << 63, u64::MAX] {
            for op in ["<", "<=", ">", ">=", "==", "!="] {
                sources.push(format!("{column} {op} {value}"));
            }
        }
    }
    sources.push((0..40).fold("@id >= 1".to_owned(), |expr, i| {
        format!(
            "@id <= 18446744073709551615 {} ({expr})",
            if i % 2 == 0 { "&" } else { "|" }
        )
    }));
    for (source, allow_uri) in sources
        .iter()
        .flat_map(|source| [true, false].map(|allow_uri| (source, allow_uri)))
    {
        let original = DslQuery::parse(source).unwrap();
        let mut residual = DslQuery::parse(source).unwrap();
        let pushed = residual.take_sql_filter(allow_uri);
        let selected = if let Some(sql) = pushed {
            if !allow_uri {
                assert!(!sql.clause().contains("uri"), "{source}");
            }
            let mut values = vec![Value::Null; 3];
            values.extend_from_slice(sql.parameters());
            let sql = format!(
                "SELECT row_id FROM captures WHERE ?1 IS NULL AND ?2 IS NULL AND ?3 IS NULL AND ({})",
                sql.clause()
            );
            db.prepare(&sql)
                .unwrap()
                .query_map(rusqlite::params_from_iter(values), |r| r.get::<_, i64>(0))
                .unwrap()
                .map(Result::unwrap)
                .collect::<Vec<_>>()
        } else {
            (0..rows.len() as i64).collect()
        };
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(
                matches(&original, row),
                selected.contains(&(i as i64)) && matches(&residual, row),
                "{source}, row {i}"
            );
        }
    }
}

#[test]
fn exact_and_subtrees_are_not_evaluated_twice() {
    let mut query =
        DslQuery::parse("(@code(ext'504') | @code(ext'502')) & @method(ext'POST') & #check()")
            .unwrap();
    assert!(query.take_sql_filter(true).is_some());
    assert!(query.matches(
        |_| panic!("already checked by SQL"),
        |_, _| true,
        |_| panic!("unused")
    ));
    let mut query = DslQuery::parse("@code(ext'504') | @code(ext'502')").unwrap();
    assert!(query.take_sql_filter(true).is_some());
    assert!(query.is_match_all());
}

#[test]
fn redacted_queries_only_recheck_uri_after_sql() {
    let mut query = DslQuery::parse("@code(ext'200') & @method(ext'GET') & @uri('safe')").unwrap();
    let sql = query.take_sql_filter(false).unwrap();
    assert!(sql.clause().contains("resp_status"));
    assert!(sql.clause().contains("method"));
    assert!(!sql.clause().contains("uri"));
    assert!(query.matches(
        |column| match column {
            FilterColumn::Uri => Some("https://example.com/safe".into()),
            _ => panic!("already checked by SQL"),
        },
        |_, _| panic!("unused"),
        |_| panic!("unused")
    ));
}

#[test]
fn oversized_extraction_falls_back_without_changing_query() {
    let source = std::iter::repeat_n("@method(ext'POST')", 129)
        .collect::<Vec<_>>()
        .join(" & ");
    let mut query = DslQuery::parse(&source).unwrap();
    assert!(query.take_sql_filter(true).is_none());
    assert!(!query.is_match_all());
    assert!(!query.matches(|_| Some("GET".into()), |_, _| true, |_| 0));
}
