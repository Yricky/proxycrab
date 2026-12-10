//! Conservative SQLite prefilters. Unsupported signed atoms become true, never false.
use super::*;
use rusqlite::types::Value;

#[derive(Debug)]
pub struct SqlFilter {
    clause: String,
    parameters: Vec<Value>,
}

impl SqlFilter {
    /// Placeholders start at ?4; slots 1..3 belong to the storage cursor and limit.
    pub fn clause(&self) -> &str {
        &self.clause
    }

    pub fn parameters(&self) -> &[Value] {
        &self.parameters
    }
}

type SqlExpr = Expr<SqlAtom>;
#[derive(Debug)]
enum SqlAtom {
    Constant(bool),
    Predicate(String, Value),
}

fn constant(value: bool) -> SqlExpr {
    Expr::Atom(SqlAtom::Constant(value))
}

fn junction(mut values: Vec<SqlExpr>, and: bool) -> SqlExpr {
    if values
        .iter()
        .any(|v| matches!(v, Expr::Atom(SqlAtom::Constant(b)) if *b != and))
    {
        return constant(!and);
    }
    values.retain(|v| !matches!(v, Expr::Atom(SqlAtom::Constant(b)) if *b == and));
    match values.len() {
        0 => constant(and),
        1 => values.pop().unwrap(),
        _ if and => Expr::And(values),
        _ => Expr::Or(values),
    }
}

fn within_budget<T>(
    expr: &Expr<T>,
    budget: &mut usize,
    atom: impl Copy + Fn(&T, &mut usize) -> bool,
) -> bool {
    let Some(left) = budget.checked_sub(1) else {
        return false;
    };
    *budget = left;
    match expr {
        Expr::Atom(a) => atom(a, budget),
        Expr::Not(e) => within_budget(e, budget, atom),
        Expr::And(es) | Expr::Or(es) => es.iter().all(|e| within_budget(e, budget, atom)),
    }
}

/// Carry polarity instead of expanding to DNF/CNF. The flag means exact equivalence.
fn project<T>(
    expr: &Expr<T>,
    negated: bool,
    atom: impl Copy + Fn(&T) -> (SqlExpr, bool),
) -> (SqlExpr, bool) {
    match expr {
        Expr::Atom(a) => {
            let (sql, exact) = atom(a);
            if !exact {
                // Even !unsupported must be relaxed to true.
                (constant(true), false)
            } else if negated {
                let sql = match sql {
                    Expr::Atom(SqlAtom::Constant(b)) => constant(!b),
                    _ => Expr::Not(Box::new(sql)),
                };
                (sql, true)
            } else {
                (sql, true)
            }
        }
        Expr::Not(e) => project(e, !negated, atom),
        Expr::And(es) | Expr::Or(es) => {
            let mut exact = true;
            let values = es
                .iter()
                .map(|e| {
                    let (sql, child_exact) = project(e, negated, atom);
                    exact &= child_exact;
                    sql
                })
                .collect();
            (
                junction(values, matches!(expr, Expr::And(_)) != negated),
                exact,
            )
        }
    }
}

fn column(query: &ColumnQuery, allow_uri: bool) -> (SqlExpr, bool) {
    let name = match query.column {
        FilterColumn::Uri if !allow_uri => return (constant(true), false),
        FilterColumn::Method => "method",
        FilterColumn::Uri => "uri",
        FilterColumn::Source => "source",
        FilterColumn::Stage => "stage",
        FilterColumn::Code => "resp_status",
        FilterColumn::Script { .. } => return (constant(true), false),
    };
    project(&query.condition, false, |condition| {
        let predicate = match condition {
            Condition::Error => return (constant(false), true),
            Condition::Regex(_) => return (constant(true), false),
            Condition::Exact(value) if name == "resp_status" => {
                let value = if value == "..." {
                    Value::Null
                } else if let Ok(n) = value.parse::<u16>() {
                    if n.to_string() != *value {
                        return (constant(false), true);
                    }
                    Value::Integer(n.into())
                } else {
                    return (constant(false), true);
                };
                SqlAtom::Predicate("resp_status IS ?".into(), value)
            }
            Condition::Contains(_) if name == "resp_status" => return (constant(true), false),
            Condition::Exact(value) => SqlAtom::Predicate(
                format!("{name} COLLATE BINARY IS ?"),
                Value::Text(value.clone()),
            ),
            Condition::Contains(value) => {
                SqlAtom::Predicate(format!("instr({name}, ?) > 0"), Value::Text(value.clone()))
            }
        };
        (Expr::Atom(predicate), true)
    })
}

fn query_atom(atom: &QueryAtom, allow_uri: bool) -> (SqlExpr, bool) {
    match atom {
        QueryAtom::Column(c) => column(c, allow_uri),
        QueryAtom::Filter { .. } => (constant(true), false),
        QueryAtom::Comparison { column, op, value } => {
            let name = match column {
                NumericColumn::Id => "id",
                NumericColumn::CreatedAt => "created_at",
                NumericColumn::UpdatedAt => "updated_at",
            };
            let operator = match op {
                ComparisonOp::Greater => ">",
                ComparisonOp::GreaterEqual => ">=",
                ComparisonOp::Less => "<",
                ComparisonOp::LessEqual => "<=",
                ComparisonOp::Equal => "IS",
                ComparisonOp::NotEqual => "IS NOT",
            };
            let comparison = format!("{name} {operator} ?");
            // Storage reads i64 as u64. Preserve that unsigned ordering even for
            // negative stored values and RHS literals above i64::MAX.
            let clause = if matches!(op, ComparisonOp::Equal | ComparisonOp::NotEqual) {
                comparison
            } else {
                let greater = matches!(op, ComparisonOp::Greater | ComparisonOp::GreaterEqual);
                let high = *value > i64::MAX as u64;
                let sign = if greater { "<" } else { ">=" };
                let join = if greater == high { "AND" } else { "OR" };
                format!("({name} {sign} 0 {join} {comparison})")
            };
            (
                Expr::Atom(SqlAtom::Predicate(clause, Value::Integer(*value as i64))),
                true,
            )
        }
    }
}

/// Split only positive ANDs. Mixed OR/NOT subtrees keep their original residual.
fn split(expr: Expr<QueryAtom>, allow_uri: bool) -> (SqlExpr, Option<Expr<QueryAtom>>) {
    if let Expr::And(values) = expr {
        let mut sql = Vec::new();
        let mut residual = Vec::new();
        for value in values {
            let (predicate, rest) = split(value, allow_uri);
            sql.push(predicate);
            residual.extend(rest);
        }
        (
            junction(sql, true),
            (!residual.is_empty()).then_some(Expr::And(residual)),
        )
    } else {
        let (sql, exact) = project(&expr, false, |atom| query_atom(atom, allow_uri));
        (sql, (!exact).then_some(expr))
    }
}

fn render(expr: SqlExpr, sql: &mut SqlFilter) {
    match expr {
        Expr::Atom(SqlAtom::Constant(b)) => sql.clause.push(if b { '1' } else { '0' }),
        Expr::Atom(SqlAtom::Predicate(clause, value)) => {
            sql.clause
                .push_str(&clause.replace('?', &format!("?{}", sql.parameters.len() + 4)));
            sql.parameters.push(value);
        }
        Expr::Not(e) => {
            sql.clause.push_str("NOT (");
            render(*e, sql);
            sql.clause.push(')');
        }
        Expr::And(values) => render_junction(values, sql, " AND "),
        Expr::Or(values) => render_junction(values, sql, " OR "),
    }
}

fn render_junction(values: Vec<SqlExpr>, sql: &mut SqlFilter, join: &str) {
    sql.clause.push('(');
    for (i, value) in values.into_iter().enumerate() {
        if i > 0 {
            sql.clause.push_str(join)
        }
        render(value, sql);
    }
    sql.clause.push(')');
}

impl DslQuery {
    /// Extract a necessary SQL prefilter and retain only conservatively needed Rust checks.
    /// Set allow_uri=false for redacted range queries; explicit-ID reads retain their original DSL.
    pub fn take_sql_filter(&mut self, allow_uri: bool) -> Option<SqlFilter> {
        let expression = self.expression.as_ref()?;
        // Avoid SQLite expression/parameter limits; oversized DSLs keep the old path.
        if !within_budget(expression, &mut 128, |a, budget| match a {
            QueryAtom::Column(c) => within_budget(&c.condition, budget, |_, _| true),
            _ => true,
        }) {
            return None;
        }
        let (sql, residual) = split(expression.clone(), allow_uri);
        if matches!(sql, Expr::Atom(SqlAtom::Constant(true))) {
            return None;
        }
        let mut filter = SqlFilter {
            clause: String::new(),
            parameters: Vec::new(),
        };
        render(sql, &mut filter);
        self.expression = residual;
        Some(filter)
    }

    pub fn is_match_all(&self) -> bool {
        self.expression.is_none()
    }
}
