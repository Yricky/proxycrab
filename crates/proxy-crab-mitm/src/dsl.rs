//! Column predicates, builtin numeric comparisons and named Lua calls. Literals compile before evaluation.
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
};

mod sql;
pub use sql::SqlFilter;

use fancy_regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    model::{FilterColumn, ScriptKind},
    workspace::validate_script_name,
};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DslDiagnostic {
    pub message: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DslReferenceKind {
    Column,
    Filter,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DslReference {
    pub kind: DslReferenceKind,
    pub id: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DslValidation {
    pub diagnostics: Vec<DslDiagnostic>,
    pub references: Vec<DslReference>,
}

struct ParseError {
    message: String,
    span: Range<usize>,
}

/// Keep references parsed before the first syntax error, including incomplete calls.
/// Offsets are zero-based UTF-16 code units with an exclusive end (Monaco-compatible).
pub fn validate_dsl(source: &str) -> DslValidation {
    if source.len() > 65_536 {
        return DslValidation {
            diagnostics: vec![DslDiagnostic {
                message: "DSL exceeds 64 KiB".into(),
                start: 0,
                end: source.encode_utf16().count(),
            }],
            references: vec![],
        };
    }
    let mut offsets = vec![0; source.len() + 1];
    let mut utf16 = 0;
    for (byte, character) in source.char_indices() {
        offsets[byte] = utf16;
        utf16 += character.len_utf16();
        offsets[byte + character.len_utf8()] = utf16;
    }
    let mut parser = Parser::new(source);
    let diagnostics = parser
        .expression()
        .err()
        .map(|error| DslDiagnostic {
            message: error.message,
            start: offsets[error.span.start],
            end: offsets[error.span.end],
        })
        .into_iter()
        .collect();
    let references = parser
        .references
        .into_iter()
        .map(|(span, kind, id)| DslReference {
            kind: if kind == ScriptKind::Column {
                DslReferenceKind::Column
            } else {
                DslReferenceKind::Filter
            },
            id,
            start: offsets[span.start],
            end: offsets[span.end],
        })
        .collect();
    DslValidation {
        diagnostics,
        references,
    }
}

#[derive(Debug, Clone)]
enum Expr<T> {
    Atom(T),
    Not(Box<Self>),
    And(Vec<Self>),
    Or(Vec<Self>),
}

impl<T> Expr<T> {
    fn matches(&self, atom: &mut impl FnMut(&T) -> bool) -> bool {
        match self {
            Self::Atom(value) => atom(value),
            Self::Not(value) => !value.matches(atom),
            Self::And(values) => values.iter().all(|value| value.matches(atom)),
            Self::Or(values) => values.iter().any(|value| value.matches(atom)),
        }
    }
}

#[derive(Debug, Clone)]
enum Condition {
    Contains(String),
    Exact(String),
    Regex(Regex),
    Error,
}

impl Condition {
    fn matches(&self, value: Option<&str>) -> bool {
        match (self, value) {
            (Self::Error, None) => true,
            (Self::Contains(input), Some(value)) => value.contains(input),
            (Self::Exact(input), Some(value)) => value == input,
            (Self::Regex(regex), Some(value)) => regex.is_match(value).unwrap_or(false),
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
struct ColumnQuery {
    column: FilterColumn,
    condition: Expr<Condition>,
}

#[derive(Debug, Clone, Copy)]
pub enum NumericColumn {
    Id,
    CreatedAt,
    UpdatedAt,
}

#[derive(Debug, Clone, Copy)]
enum ComparisonOp {
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    Equal,
    NotEqual,
}

impl ComparisonOp {
    fn matches(self, left: u64, right: u64) -> bool {
        match self {
            Self::Greater => left > right,
            Self::GreaterEqual => left >= right,
            Self::Less => left < right,
            Self::LessEqual => left <= right,
            Self::Equal => left == right,
            Self::NotEqual => left != right,
        }
    }
}

fn parse_timestamp(value: &str) -> Result<u64, String> {
    let format = time::format_description::parse_borrowed::<1>(
        "[year]-[month]-[day] [hour]:[minute]:[second] GMT[offset_hour sign:mandatory]:[offset_minute]"
    ).expect("static timestamp format");
    let instant = time::OffsetDateTime::parse(value, &format)
        .map_err(|error| format!("invalid timestamp: {error}"))?;
    if instant.offset().whole_hours().unsigned_abs() > 23 {
        return Err("invalid timestamp: GMT offset hour must be 00..23".into());
    }
    u64::try_from(instant.unix_timestamp_nanos() / 1_000_000)
        .map_err(|_| "timestamp precedes the Unix epoch".into())
}

#[derive(Debug, Clone)]
enum QueryAtom {
    Column(ColumnQuery),
    Filter {
        script_name: String,
        input: String,
    },
    Comparison {
        column: NumericColumn,
        op: ComparisonOp,
        value: u64,
    },
}

#[derive(Debug)]
pub struct DslQuery {
    expression: Option<Expr<QueryAtom>>,
    columns: Vec<FilterColumn>,
    references: Vec<(Range<usize>, ScriptKind, String)>,
}

impl DslQuery {
    pub fn parse(source: &str) -> Result<Self, String> {
        let mut parser = Parser::new(source);
        let expression = parser
            .expression()
            .map_err(|error| format!("DSL at byte {}: {}", error.span.start + 1, error.message))?;
        Ok(Self {
            expression,
            columns: parser.columns,
            references: parser.references,
        })
    }

    pub fn columns(&self) -> &[FilterColumn] {
        &self.columns
    }

    pub fn script_names(&self, kind: ScriptKind) -> BTreeSet<&str> {
        self.references
            .iter()
            .filter(|(_, reference_kind, _)| *reference_kind == kind)
            .map(|(_, _, name)| name.as_str())
            .collect()
    }

    /// Rewrite identifiers only, preserving quotes, whitespace and string contents.
    pub fn rename_script(&self, source: &str, kind: ScriptKind, old: &str, new: &str) -> String {
        let mut result = String::new();
        let mut cursor = 0;
        for (span, reference_kind, name) in &self.references {
            if *reference_kind == kind && name == old {
                result.push_str(&source[cursor..span.start]);
                result.push_str(new);
                cursor = span.end;
            }
        }
        result.push_str(&source[cursor..]);
        result
    }

    /// None is a failed column computation; successful empty strings stay ordinary values.
    pub fn matches(
        &self,
        mut resolve: impl FnMut(&FilterColumn) -> Option<String>,
        mut filter: impl FnMut(&str, &str) -> bool,
        mut number: impl FnMut(NumericColumn) -> u64,
    ) -> bool {
        let mut values = HashMap::new();
        self.expression.as_ref().is_none_or(|expression| {
            expression.matches(&mut |atom| match atom {
                QueryAtom::Column(query) => {
                    let value = values
                        .entry(query.column.clone())
                        .or_insert_with(|| resolve(&query.column));
                    query
                        .condition
                        .matches(&mut |condition| condition.matches(value.as_deref()))
                }
                QueryAtom::Filter { script_name, input } => filter(script_name, input),
                QueryAtom::Comparison { column, op, value } => op.matches(number(*column), *value),
            })
        })
    }

    fn atom(parser: &mut Parser<'_>) -> Result<QueryAtom, ParseError> {
        if !parser.take("#") {
            return Self::column(parser);
        }
        let start = parser.pos;
        let name = parser.identifier();
        validate_script_name(name)
            .map_err(|_| parser.error_at(start..parser.pos, "invalid filter script path"))?;
        parser
            .references
            .push((start..parser.pos, ScriptKind::Filter, name.into()));
        parser.expect("(")?;
        parser.whitespace();
        let input = if parser.take(")") {
            String::new()
        } else {
            let value = parser.string()?;
            parser.expect(")")?;
            value
        };
        Ok(QueryAtom::Filter {
            script_name: name.into(),
            input,
        })
    }

    fn column(parser: &mut Parser<'_>) -> Result<QueryAtom, ParseError> {
        parser.whitespace();
        let start = parser.pos;
        let builtin = parser.take("@");
        let name = parser.identifier();
        let end = parser.pos;
        if builtin {
            let numeric = match name {
                "id" => Some(NumericColumn::Id),
                "created_at" => Some(NumericColumn::CreatedAt),
                "updated_at" => Some(NumericColumn::UpdatedAt),
                _ => None,
            };
            if let Some(column) = numeric {
                return Self::comparison(parser, column);
            }
        }
        let column = if builtin {
            match name {
                "method" => FilterColumn::Method,
                "uri" => FilterColumn::Uri,
                "code" => FilterColumn::Code,
                "source" => FilterColumn::Source,
                "stage" => FilterColumn::Stage,
                _ => return Err(parser.error_at(start..end, "unknown built-in column")),
            }
        } else {
            validate_script_name(name)
                .map_err(|_| parser.error_at(start..end, "invalid column script path"))?;
            parser
                .references
                .push((start..end, ScriptKind::Column, name.into()));
            FilterColumn::Script {
                script_name: name.into(),
            }
        };
        parser.columns.push(column.clone());
        parser.expect("(")?;
        let condition = parser.or(Self::condition)?;
        parser.expect(")")?;
        Ok(QueryAtom::Column(ColumnQuery { column, condition }))
    }

    fn comparison(parser: &mut Parser<'_>, column: NumericColumn) -> Result<QueryAtom, ParseError> {
        parser.whitespace();
        let op = [
            (">=", ComparisonOp::GreaterEqual),
            ("<=", ComparisonOp::LessEqual),
            ("==", ComparisonOp::Equal),
            ("!=", ComparisonOp::NotEqual),
            (">", ComparisonOp::Greater),
            ("<", ComparisonOp::Less),
        ]
        .into_iter()
        .find_map(|(token, op)| parser.take(token).then_some(op))
        .ok_or_else(|| parser.error("expected >, >=, <, <=, == or !="))?;
        parser.whitespace();
        let start = parser.pos;
        let value = if parser.take("timestamp") {
            let literal = parser.string()?;
            if matches!(column, NumericColumn::Id) {
                return Err(
                    parser.error_at(start..parser.pos, "@id requires a non-negative integer")
                );
            }
            parse_timestamp(&literal).map_err(|error| parser.error_at(start..parser.pos, &error))?
        } else {
            while parser.peek().is_some_and(|c| c.is_ascii_digit()) {
                parser.next();
            }
            if start == parser.pos {
                return Err(parser.error("expected non-negative integer or timestamp literal"));
            }
            parser.source[start..parser.pos]
                .parse::<u64>()
                .map_err(|_| parser.error_at(start..parser.pos, "integer exceeds u64 range"))?
        };
        Ok(QueryAtom::Comparison { column, op, value })
    }

    fn condition(parser: &mut Parser<'_>) -> Result<Condition, ParseError> {
        parser.whitespace();
        let start = parser.pos;
        let prefix = parser.identifier();
        if prefix == "error" {
            return Ok(Condition::Error);
        }
        if !matches!(prefix, "" | "reg" | "ext") {
            return Err(parser.error_at(
                start..parser.pos,
                "expected quoted string, reg, ext or error",
            ));
        }
        // A prefix belongs directly to its quoted literal.
        let value = parser.string()?;
        match prefix {
            "reg" => Regex::new(&value).map(Condition::Regex).map_err(|error| {
                parser.error_at(start..parser.pos, &format!("invalid regex: {error}"))
            }),
            "ext" => Ok(Condition::Exact(value)),
            _ => Ok(Condition::Contains(value)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regex_runtime_error_is_false_and_not_a_column_error() {
        let regex = fancy_regex::RegexBuilder::new(r"(?:(a|aa)+)\1")
            .backtrack_limit(0)
            .build()
            .unwrap();
        assert!(regex.is_match("aa").is_err());
        let condition = Expr::Atom(Condition::Regex(regex));
        assert!(!condition.matches(&mut |atom| atom.matches(Some("aa"))));
        assert!(Expr::Not(Box::new(condition)).matches(&mut |atom| atom.matches(Some("aa"))));
        assert!(!Condition::Error.matches(Some("aa")));
    }
}

struct Parser<'a> {
    source: &'a str,
    pos: usize,
    depth: usize,
    columns: Vec<FilterColumn>,
    references: Vec<(Range<usize>, ScriptKind, String)>,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            pos: 0,
            depth: 0,
            columns: Vec::new(),
            references: Vec::new(),
        }
    }

    fn expression(&mut self) -> Result<Option<Expr<QueryAtom>>, ParseError> {
        if self.source.len() > 65_536 {
            return Err(self.error_at(0..self.source.len(), "DSL exceeds 64 KiB"));
        }
        self.whitespace();
        let expression = if self.pos == self.source.len() {
            None
        } else {
            Some(self.or(DslQuery::atom)?)
        };
        self.whitespace();
        if self.pos != self.source.len() {
            return Err(self.error("unexpected token"));
        }
        Ok(expression)
    }

    fn error_at(&self, span: Range<usize>, message: &str) -> ParseError {
        ParseError {
            span,
            message: message.into(),
        }
    }

    fn error(&self, message: &str) -> ParseError {
        self.error_at(
            self.pos..self.pos + self.peek().map_or(0, char::len_utf8),
            message,
        )
    }

    fn whitespace(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.next();
        }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.pos..].chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn take(&mut self, token: &str) -> bool {
        if self.source[self.pos..].starts_with(token) {
            self.pos += token.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &str) -> Result<(), ParseError> {
        self.whitespace();
        if self.take(token) {
            Ok(())
        } else {
            Err(self.error(&format!("expected {token}")))
        }
    }

    fn identifier(&mut self) -> &'a str {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '-'))
        {
            self.next();
        }
        &self.source[start..self.pos]
    }

    fn string(&mut self) -> Result<String, ParseError> {
        let start = self.pos;
        let quote = self
            .next()
            .ok_or_else(|| self.error("expected quoted string"))?;
        if !matches!(quote, '\'' | '"') {
            return Err(self.error_at(start..self.pos, "expected quoted string"));
        }
        let mut value = String::new();
        while let Some(c) = self.next() {
            if c == quote {
                return Ok(value);
            }
            if c == '\\'
                && self
                    .peek()
                    .is_some_and(|next| next == quote || next == '\\')
            {
                value.push(self.next().unwrap());
            } else {
                value.push(c);
            }
        }
        Err(self.error_at(start..self.pos, "unterminated string"))
    }

    fn or<T>(
        &mut self,
        atom: fn(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Expr<T>, ParseError> {
        let mut values = vec![self.and(atom)?];
        loop {
            self.whitespace();
            if !self.take("|") {
                break;
            }
            self.take("|");
            values.push(self.and(atom)?);
        }
        Ok(if values.len() == 1 {
            values.pop().unwrap()
        } else {
            Expr::Or(values)
        })
    }

    fn and<T>(
        &mut self,
        atom: fn(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Expr<T>, ParseError> {
        let mut values = vec![self.unary(atom)?];
        loop {
            self.whitespace();
            if !self.take("&") {
                break;
            }
            self.take("&");
            values.push(self.unary(atom)?);
        }
        Ok(if values.len() == 1 {
            values.pop().unwrap()
        } else {
            Expr::And(values)
        })
    }

    fn unary<T>(
        &mut self,
        atom: fn(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Expr<T>, ParseError> {
        self.whitespace();
        self.depth += 1;
        if self.depth > 64 {
            return Err(self.error("expression nesting exceeds 64"));
        }
        let result = if self.take("!") {
            self.unary(atom).map(|value| Expr::Not(Box::new(value)))
        } else if self.take("(") {
            let value = self.or(atom)?;
            self.expect(")")?;
            Ok(value)
        } else {
            atom(self).map(Expr::Atom)
        };
        self.depth -= 1;
        result
    }
}
