use proxy_crab_mitm::{
    dsl::{DslQuery, NumericColumn, validate_dsl},
    model::FilterColumn,
};

fn matches(source: &str, id: u64, created: u64, updated: u64) -> bool {
    DslQuery::parse(source).unwrap().matches(
        |column| {
            Some(
                if matches!(column, FilterColumn::Uri) {
                    "https://example.com"
                } else {
                    "POST"
                }
                .into(),
            )
        },
        |name, input| name == "allow" && input == "yes",
        |column| match column {
            NumericColumn::Id => id,
            NumericColumn::CreatedAt => created,
            NumericColumn::UpdatedAt => updated,
        },
    )
}

#[test]
fn six_comparisons_use_exact_unsigned_integers() {
    for (op, expected) in [
        (">", [false, false, true]),
        (">=", [false, true, true]),
        ("<", [true, false, false]),
        ("<=", [true, true, false]),
        ("==", [false, true, false]),
        ("!=", [true, false, true]),
    ] {
        for (id, expected) in [19, 20, 21].into_iter().zip(expected) {
            assert_eq!(matches(&format!("@id {op} 20"), id, 0, 0), expected);
        }
    }
    assert!(matches(
        "@id==9007199254740993",
        9_007_199_254_740_993,
        0,
        0
    ));
    assert!(matches("@id == 18446744073709551615", u64::MAX, 0, 0));
    assert!(matches(
        "@created_at >= 1000 & @updated_at > 1000",
        0,
        1000,
        1001
    ));
    assert!(matches(
        "!(@id <= 20) & @uri('example') | #allow('yes')",
        21,
        0,
        0
    ));
    assert!(!matches("!@id > 20 & @created_at == 1000", 21, 1000, 0));
}

#[test]
fn timestamps_are_utc_millisecond_instants_not_formatted_strings() {
    let millis = time::Date::from_calendar_date(2026, time::Month::December, 1)
        .unwrap()
        .with_hms(12, 36, 11)
        .unwrap()
        .assume_utc()
        .unix_timestamp() as u64
        * 1000;
    let source = "@created_at <= timestamp'2026-12-01 20:36:11 GMT+08:00'";
    assert!(matches(source, 0, millis, 0));
    assert!(!matches(source, 0, millis + 1, 0));
    assert!(matches(
        "@updated_at==timestamp\"2026-12-01 12:36:11 GMT+00:00\"",
        0,
        0,
        millis
    ));
    assert!(matches(
        "@created_at==timestamp'1970-01-01 00:00:00 GMT+00:00'",
        0,
        0,
        0
    ));
    assert!(matches(
        "@created_at==timestamp'1969-12-31 23:00:00 GMT-01:00'",
        0,
        0,
        0
    ));
    assert!(DslQuery::parse(source).unwrap().columns().is_empty());
}

#[test]
fn invalid_types_operators_dates_and_overflow_have_validation_ranges() {
    for source in [
        "@id > -1",
        "@id > +1",
        "@id > 1.5",
        "@id > 2e3",
        "@id > '20'",
        "@id > 18446744073709551616",
        "@id = 1",
        "@id('20')",
        "@code > 500",
        "custom > 20",
        "@id > timestamp'1970-01-01 00:00:00 GMT+00:00'",
        "@created_at < timestamp'2026-02-30 20:36:11 GMT+08:00'",
        "@created_at < timestamp'2026-12-01 20:36:11'",
        "@created_at < timestamp'2026-12-01 20:36:11 GMT+25:00'",
        "@created_at < timestamp'1969-12-31 23:59:59 GMT+00:00'",
    ] {
        assert!(DslQuery::parse(source).is_err(), "accepted {source}");
        assert!(!validate_dsl(source).diagnostics.is_empty(), "{source}");
    }
    let source = "@uri('🙂') & @created_at < timestamp'not a date'";
    let diagnostic = &validate_dsl(source).diagnostics[0];
    let start = source[..source.find("timestamp").unwrap()]
        .encode_utf16()
        .count();
    assert_eq!(
        (diagnostic.start, diagnostic.end),
        (start, source.encode_utf16().count())
    );
}
