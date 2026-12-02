use proxy_crab_mitm::dsl::{DslReferenceKind, validate_dsl};

fn offset(source: &str, needle: &str) -> usize {
    source[..source.find(needle).unwrap()]
        .encode_utf16()
        .count()
}

#[test]
fn validation_returns_utf16_ranges_and_typed_references() {
    let source = "@uri('🙂') & 列名('x') | #𐐀filter()";
    let result = validate_dsl(source);
    assert!(result.diagnostics.is_empty());
    assert_eq!(result.references.len(), 2);
    let column = &result.references[0];
    assert_eq!(column.kind, DslReferenceKind::Column);
    assert_eq!(column.id, "列名");
    assert_eq!(
        (column.start, column.end),
        (offset(source, "列名"), offset(source, "列名") + 2)
    );
    let filter = &result.references[1];
    assert_eq!(filter.kind, DslReferenceKind::Filter);
    assert_eq!(
        (filter.start, filter.end),
        (offset(source, "𐐀filter"), offset(source, "𐐀filter") + 8)
    );
}

#[test]
fn invalid_drafts_keep_partial_references_and_precise_diagnostics() {
    let source = "列名('x') & #business/filter(";
    let result = validate_dsl(source);
    assert_eq!(result.references.len(), 2);
    assert_eq!(result.references[1].id, "business/filter");
    assert_eq!(result.diagnostics.len(), 1);
    assert!(result.diagnostics[0].message.contains("quoted string"));

    let source = "@uri('🙂') & @unknown('x')";
    let result = validate_dsl(source);
    assert_eq!(
        (result.diagnostics[0].start, result.diagnostics[0].end),
        (offset(source, "@unknown"), offset(source, "@unknown") + 8)
    );
    let source = "@uri(reg'[')";
    let result = validate_dsl(source);
    assert!(result.diagnostics[0].message.contains("invalid regex"));
    assert_eq!(
        (result.diagnostics[0].start, result.diagnostics[0].end),
        (5, 11)
    );
    assert!(validate_dsl(" \n ").diagnostics.is_empty());
}
