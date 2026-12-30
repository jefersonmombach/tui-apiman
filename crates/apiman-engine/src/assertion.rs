//! Assertion operators.

use apiman_core::request::Assertion;
use regex_lite::Regex;
use serde_json::{Number, Value};

use crate::error::EngineError;
use crate::expression::{self, ResponseValues, Target, value_text};

/// The result of one assertion.
pub(crate) struct Outcome {
    pub(crate) actual: Option<String>,
    /// The header that the expression selects.
    pub(crate) header: Option<String>,
    /// `None` means that the assertion passed.
    pub(crate) error: Option<EngineError>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operator {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    Contains,
    NotContains,
    Matches,
    IsDefined,
}

impl Operator {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "eq" => Self::Eq,
            "neq" => Self::Neq,
            "gt" => Self::Gt,
            "gte" => Self::Gte,
            "lt" => Self::Lt,
            "lte" => Self::Lte,
            "contains" => Self::Contains,
            "notContains" => Self::NotContains,
            "matches" => Self::Matches,
            "isDefined" => Self::IsDefined,
            _ => return None,
        })
    }
}

fn unquoted(text: &str) -> Option<&str> {
    let quote = text
        .chars()
        .next()
        .filter(|c| matches!(c, '\'' | '"' | '`'))?;
    text.get(1..)?.strip_suffix(quote)
}

/// The typed form of the expected text.
fn expected_value(text: &str) -> Value {
    if let Some(string) = unquoted(text) {
        return Value::String(string.to_owned());
    }
    match text {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" => Value::Null,
        _ => serde_json::from_str::<Number>(text)
            .map_or_else(|_| Value::String(text.to_owned()), Value::Number),
    }
}

/// Equal types and values. The numbers `1` and `1.0` are equal.
fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => match (a.as_i128(), b.as_i128()) {
            (Some(a), Some(b)) => a == b,
            _ => a.as_f64() == b.as_f64(),
        },
        _ => a == b,
    }
}

/// Applies an operator. An incorrect type gives false.
fn holds(
    operator: Operator,
    actual: &Value,
    expected: &str,
    header: bool,
) -> Result<bool, EngineError> {
    let text = unquoted(expected).unwrap_or(expected);
    let value = expected_value(expected);
    let same = || {
        if header {
            actual.as_str() == Some(text)
        } else {
            equal(actual, &value)
        }
    };
    let numbers = || {
        let actual = match actual {
            Value::String(text) if header => text.trim().parse().ok(),
            other => other.as_f64(),
        };
        actual.zip(value.as_f64())
    };
    let contains = || match actual {
        Value::String(actual) => Some(actual.contains(text)),
        Value::Array(items) => Some(items.iter().any(|item| equal(item, &value))),
        _ => None,
    };
    Ok(match operator {
        Operator::Eq => same(),
        Operator::Neq => !same(),
        Operator::Gt => numbers().is_some_and(|(a, b)| a > b),
        Operator::Gte => numbers().is_some_and(|(a, b)| a >= b),
        Operator::Lt => numbers().is_some_and(|(a, b)| a < b),
        Operator::Lte => numbers().is_some_and(|(a, b)| a <= b),
        Operator::Contains => contains() == Some(true),
        Operator::NotContains => contains() == Some(false),
        Operator::Matches => {
            // The slashes are delimiters only if the text has both.
            let pattern = text
                .strip_prefix('/')
                .and_then(|rest| rest.strip_suffix('/'))
                .unwrap_or(text);
            let regex = Regex::new(pattern).map_err(|_| EngineError::InvalidPattern {
                pattern: pattern.to_owned(),
            })?;
            matches!(actual, Value::String(_) | Value::Number(_))
                && regex.is_match(&value_text(actual))
        }
        Operator::IsDefined => true,
    })
}

/// Checks one assertion. The variables of its value are already resolved.
pub(crate) fn evaluate(assertion: &Assertion, values: &ResponseValues<'_>) -> Outcome {
    let mut outcome = Outcome {
        actual: None,
        header: None,
        error: None,
    };
    let failed = || EngineError::AssertionFailed {
        expression: assertion.expression.clone(),
        operator: assertion.operator.clone(),
    };
    let target = expression::parse(&assertion.expression);
    if let Ok(Target::Header(header)) = &target {
        outcome.header = Some(header.clone());
    }
    let Some(operator) = Operator::parse(&assertion.operator) else {
        outcome.error = Some(EngineError::UnknownOperator {
            operator: assertion.operator.clone(),
        });
        return outcome;
    };
    let result = target.and_then(|target| {
        let actual = values.get(&target, &assertion.expression)?;
        // A report must not contain a full response body (FR-095).
        if !matches!(&target, Target::Body(path) if path.is_empty()) {
            // The caller redacts the text before it shortens it.
            outcome.actual = Some(value_text(&actual).into_owned());
        }
        let expected = assertion.value.as_deref().unwrap_or_default();
        holds(operator, &actual, expected, outcome.header.is_some())
    });
    outcome.error = match result {
        Ok(true) => None,
        Ok(false) => Some(failed()),
        // A missing value is not an error of the path for `isDefined`.
        Err(EngineError::ValueNotFound { .. }) if operator == Operator::IsDefined => Some(failed()),
        Err(error) => Some(error),
    };
    outcome
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use apiman_core::response::{ResponseBodyWriter, ResponseModel};

    use super::*;

    fn response(ram_limit: u64, body: &str) -> ResponseModel {
        let mut writer = ResponseBodyWriter::new(ram_limit, None);
        writer.write_chunk(body.as_bytes()).unwrap();
        ResponseModel::new(
            200,
            vec![
                ("X-Count".into(), "10".into()),
                ("Vary".into(), "a".into()),
                ("vary".into(), "b".into()),
            ],
            Duration::from_millis(15),
            writer.finish().unwrap(),
        )
    }

    fn key(
        response: &ResponseModel,
        expression: &str,
        operator: &str,
        value: &str,
    ) -> &'static str {
        let assertion = Assertion {
            expression: expression.into(),
            operator: operator.into(),
            value: Some(value.into()),
            disabled: false,
        };
        evaluate(&assertion, &ResponseValues::new(response))
            .error
            .map_or("passed", |error| error.key())
    }

    #[test]
    fn applies_each_operator() {
        let body = r#"{"n":1,"s":"abc","list":[1,"x"],"none":null,"t":true,"o":{}}"#;
        let response = response(1024, body);
        for (expression, operator, value) in [
            ("res.status", "eq", "200"),
            ("res.status", "neq", "'200'"),
            ("res.status", "gte", "200"),
            ("res.status", "lte", "200.0"),
            ("res.responseTime", "lt", "16"),
            ("res.responseTime", "gt", "14"),
            ("res.headers.x-count", "eq", "10"),
            ("res.headers.X-COUNT", "gt", "9"),
            ("res.headers.vary", "eq", "a, b"),
            ("res.body.n", "eq", "1.0"),
            ("res.body.s", "contains", "b"),
            ("res.body.s", "notContains", "z"),
            ("res.body.s", "matches", "/^a.c$/"),
            ("res.body.n", "matches", "\\d"),
            ("res.body.list", "contains", "1"),
            ("res.body.list", "contains", "\"x\""),
            ("res.body.list", "notContains", "'1'"),
            ("res.body.none", "eq", "null"),
            ("res.body.none", "isDefined", ""),
            ("res.body.t", "eq", "true"),
        ] {
            let result = key(&response, expression, operator, value);
            assert_eq!(result, "passed", "{expression} {operator} {value}");
        }
    }

    #[test]
    fn records_each_failure() {
        let response = response(1024, r#"{"s":"5","o":{}}"#);
        let failed = "error.assertion.failed";
        for (expression, operator, value, expected) in [
            ("res.status", "eq", "201", failed),
            ("res.body.s", "eq", "5", failed),
            ("res.body.s", "gt", "1", failed),
            ("res.body.o", "contains", "a", failed),
            ("res.body.o", "notContains", "a", failed),
            ("res.body.o", "matches", "a", failed),
            ("res.body.x", "isDefined", "", failed),
            ("res.body.x", "eq", "1", "error.expression.not_found"),
            ("res.headers.none", "neq", "1", "error.expression.not_found"),
            (
                "res.body.s",
                "matches",
                "(",
                "error.assertion.invalid_pattern",
            ),
            (
                "res.body.x",
                "like",
                "1",
                "error.assertion.unknown_operator",
            ),
            ("res.getStatus()", "eq", "1", "error.expression.invalid"),
        ] {
            let result = key(&response, expression, operator, value);
            assert_eq!(result, expected, "{expression} {operator} {value}");
        }
    }

    #[test]
    fn removes_the_pattern_slashes_only_as_a_pair() {
        let response = response(1024, r#"{"s":"/usersX","p":"a/users/1"}"#);
        for (expression, value, expected) in [
            ("res.body.s", "/users/", "passed"),
            ("res.body.s", "^/users/", "error.assertion.failed"),
            ("res.body.p", "users/", "passed"),
            ("res.body.s", "/", "passed"),
        ] {
            assert_eq!(
                key(&response, expression, "matches", value),
                expected,
                "{value}"
            );
        }
    }

    #[test]
    fn reads_json_after_a_byte_order_mark() {
        let response = response(1024, "\u{feff}{\"n\":1}");
        assert_eq!(key(&response, "res.body.n", "eq", "1"), "passed");
    }

    #[test]
    fn keeps_no_full_body() {
        for body in [r#"{"a":"b"}"#, "plain"] {
            let response = response(1024, body);
            let values = ResponseValues::new(&response);
            let assertion = Assertion {
                expression: "res.body".into(),
                operator: "eq".into(),
                value: Some("x".into()),
                disabled: false,
            };
            let outcome = evaluate(&assertion, &values);
            assert_eq!(outcome.actual, None, "{body}");
            assert_eq!(outcome.error.unwrap().key(), "error.assertion.failed");
        }
    }

    #[test]
    fn handles_text_and_disk_bodies() {
        let text = response(1024, "plain");
        assert_eq!(key(&text, "res.body", "eq", "plain"), "passed");
        let result = key(&text, "res.body.a", "isDefined", "");
        assert_eq!(result, "error.expression.body_not_json");

        let disk = response(1, "{}");
        for expression in ["res.body", "res.body.a"] {
            let result = key(&disk, expression, "isDefined", "");
            assert_eq!(result, "error.expression.body_exceeds_ram_limit");
        }
        assert_eq!(key(&disk, "res.status", "eq", "200"), "passed");
    }
}
