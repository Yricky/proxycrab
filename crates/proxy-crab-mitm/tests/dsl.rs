use proxy_crab_mitm::{
    dsl::DslQuery,
    model::{FilterColumn, ScriptKind},
};

fn matches(source: &str, value: Option<&str>) -> bool {
    DslQuery::parse(source)
        .unwrap()
        .matches(|_| value.map(str::to_owned), |_, _| false, |_| 0)
}

#[test]
fn boolean_layers_and_precedence() {
    let query =
        DslQuery::parse("@code(ext'504') & @method(ext'POST') & @uri(reg'^https://.*')").unwrap();
    assert!(query.matches(
        |column| {
            Some(
                match column {
                    FilterColumn::Code => "504",
                    FilterColumn::Method => "POST",
                    _ => "https://example.com",
                }
                .into(),
            )
        },
        |_, _| false,
        |_| 0
    ));
    assert!(matches(
        "custom_col1('aaa' & 'bbb' &! 'ccc') | !@method(ext'CONNECT')",
        Some("aaa bbb")
    ));
    assert!(matches(
        "@uri(reg'^ws://.*' | reg'^wss://.*') | (@method(ext'CONNECT') & @uri('ws'))",
        Some("wss://example.com")
    ));
    assert!(matches(
        "@uri('no') || @uri('yes') && !@uri('no')",
        Some("yes")
    ));
    assert!(!matches("@uri(('yes' | 'no') & !'yes')", Some("yes")));
    assert!(matches("@uri('yes' | 'no' & 'other')", Some("yes")));
}

#[test]
fn literals_quotes_backslashes_and_newlines() {
    for (source, value) in [
        ("@uri(ext\"it's fine\")", "it's fine"),
        ("@uri(ext'say \"hello\"')", "say \"hello\""),
        (r"@uri(ext'it\'s fine')", "it's fine"),
        (r"@uri(ext'a\\b')", r"a\b"),
        (r"@uri(ext'\n')", r"\n"),
        ("@uri(ext'first\nsecond')", "first\nsecond"),
        (r"@uri(reg'^5\d{2}$')", "504"),
        (r"@uri(reg'(?i)^abc$')", "ABC"),
        (r"@uri(reg'^(?!.*xxx).*$')", "abc"),
    ] {
        assert!(matches(source, Some(value)), "{source}");
    }
    assert!(!matches("@uri('abc')", Some("ABC")));
    assert!(!matches("@uri(ext'abc')", Some("xabc")));
    assert!(matches("@uri(reg'abc')", Some("xabc")));
    assert!(matches("\n @uri('abc')\n & !@uri('no')\n", Some("abc")));
    assert!(matches(" \n\t", None));
}

#[test]
fn errors_are_column_values_not_text_or_regex_errors() {
    assert!(matches("custom(error)", None));
    assert!(!matches("custom('error')", None));
    assert!(!matches("custom(reg'.*')", None));
    assert!(matches("custom(!'aaa')", None));
    assert!(!matches("custom(!'aaa' & !error)", None));
    assert!(matches("custom('aaa' | error)", None));
    assert!(!matches("custom(error)", Some("error")));
    assert!(matches("custom('error' & !error)", Some("error")));
    assert!(matches("@code(ext'...')", Some("...")));
}

#[test]
fn paths_references_and_rename_preserve_literals() {
    let source = "business/request-id('business/request-id') | !鉴权.token(error) | business/request-id(ext'123')";
    let query = DslQuery::parse(source).unwrap();
    assert_eq!(
        query
            .script_names(ScriptKind::Column)
            .into_iter()
            .collect::<Vec<_>>(),
        ["business/request-id", "鉴权.token"]
    );
    assert_eq!(
        query.rename_script(
            source,
            ScriptKind::Column,
            "business/request-id",
            "other/id"
        ),
        "other/id('business/request-id') | !鉴权.token(error) | other/id(ext'123')"
    );
}

#[test]
fn columns_are_cached_and_evaluation_short_circuits() {
    let query = DslQuery::parse("custom('a') & custom('b') | other(error)").unwrap();
    let mut calls = 0;
    assert!(query.matches(
        |column| {
            calls += 1;
            assert_eq!(
                column,
                &FilterColumn::Script {
                    script_name: "custom".into()
                }
            );
            Some("ab".into())
        },
        |_, _| false,
        |_| 0
    ));
    assert_eq!(calls, 1);
    let mut calls = 0;
    assert!(query.matches(
        |_| {
            calls += 1;
            None
        },
        |_, _| false,
        |_| 0
    ));
    assert_eq!(calls, 2);
}

#[test]
fn filter_references_and_short_circuit_are_library_scoped() {
    let source = "same('same') | #same('same') & #other()";
    let query = DslQuery::parse(source).unwrap();
    assert_eq!(
        query
            .script_names(ScriptKind::Column)
            .into_iter()
            .collect::<Vec<_>>(),
        ["same"]
    );
    assert_eq!(
        query
            .script_names(ScriptKind::Filter)
            .into_iter()
            .collect::<Vec<_>>(),
        ["other", "same"]
    );
    assert_eq!(
        query.rename_script(source, ScriptKind::Filter, "same", "renamed"),
        "same('same') | #renamed('same') & #other()"
    );
    assert!(query.matches(
        |_| Some("same".into()),
        |_, _| panic!("short-circuited"),
        |_| 0
    ));
    let mut inputs = Vec::new();
    assert!(query.matches(
        |_| None,
        |name, input| {
            inputs.push((name.to_owned(), input.to_owned()));
            true
        },
        |_| 0
    ));
    assert_eq!(
        inputs,
        [("same".into(), "same".into()), ("other".into(), "".into())]
    );
}

#[test]
fn filter_calls_accept_one_quoted_argument_or_empty_arguments() {
    for source in [
        "#business/filter('a')",
        "#filter()",
        "#filter(\"a & b\") & @uri('x')",
        "!#鉴权.filter('line\nnext')",
    ] {
        assert!(DslQuery::parse(source).is_ok(), "{source}");
    }
    for source in [
        "#filter(error)",
        "#filter(reg'a')",
        "#filter('a' | 'b')",
        "#filter('a', 'b')",
        "custom(#filter())",
        "#../filter()",
    ] {
        assert!(DslQuery::parse(source).is_err(), "accepted {source}");
    }
}

#[test]
fn rejects_invalid_queries_before_execution() {
    for source in [
        "'abc'",
        "@unknown('x')",
        "@created_at('x')",
        "@uri()",
        "@uri(abc)",
        "@uri('x' @method('y'))",
        "@uri(@method('x'))",
        "@uri('x'))",
        "@uri('x') |",
        "@uri(ext error)",
        "@uri(reg'[')",
        "@uri('x' | reg'[')",
        "../bad('x')",
        "foo//bar('x')",
        "@uri('unterminated)",
        "@uri('x') &&& @uri('y')",
    ] {
        assert!(DslQuery::parse(source).is_err(), "accepted {source}");
    }
    let deep = format!("{}@uri('x'){}", "(".repeat(100), ")".repeat(100));
    assert!(DslQuery::parse(&deep).is_err());
    assert!(DslQuery::parse(&" ".repeat(65_537)).is_err());
}
