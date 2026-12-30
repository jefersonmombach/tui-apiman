//! The path language of assertions and captures.

use std::borrow::Cow;
use std::cell::OnceCell;

use apiman_core::response::ResponseModel;
use serde_json::Value;

use crate::error::EngineError;

/// One step into a JSON body.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Segment {
    Key(String),
    Index(usize),
}

/// The part of a response that an expression selects.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Status,
    ResponseTime,
    Header(String),
    Body(Vec<Segment>),
}

/// A response with its JSON body. The body is parsed at most one time.
pub(crate) struct ResponseValues<'a> {
    response: &'a ResponseModel,
    json: OnceCell<Option<Value>>,
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '$')
}

/// Splits `.name` into the name and the rest.
fn name(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('.')?;
    let end = text.find(|c| !is_name_char(c)).unwrap_or(text.len());
    (end > 0).then(|| text.split_at(end))
}

/// Splits `["text"]` into the text and the rest.
fn quoted(text: &str) -> Option<(String, &str)> {
    let text = text.strip_prefix("[\"")?;
    let mut result = String::new();
    let mut chars = text.chars();
    loop {
        match chars.next()? {
            '"' => return Some((result, chars.as_str().strip_prefix(']')?)),
            '\\' => result.push(chars.next().filter(|c| matches!(c, '"' | '\\'))?),
            c => result.push(c),
        }
    }
}

/// Splits `[index]` into the number and the rest.
fn index(text: &str) -> Option<(usize, &str)> {
    let (digits, rest) = text.strip_prefix('[')?.split_once(']')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, rest))
}

fn segments(mut text: &str) -> Option<Vec<Segment>> {
    let mut segments = Vec::new();
    while !text.is_empty() {
        let (segment, rest) = if let Some((name, rest)) = name(text) {
            (Segment::Key(name.to_owned()), rest)
        } else if let Some((key, rest)) = quoted(text) {
            (Segment::Key(key), rest)
        } else {
            let (index, rest) = index(text)?;
            (Segment::Index(index), rest)
        };
        segments.push(segment);
        text = rest;
    }
    Some(segments)
}

fn target(expression: &str) -> Option<Target> {
    let text = expression.strip_prefix("res.")?;
    match text {
        "status" => return Some(Target::Status),
        "responseTime" => return Some(Target::ResponseTime),
        _ => {}
    }
    if let Some(rest) = text.strip_prefix("headers") {
        let (header, rest) = match name(rest) {
            Some((header, rest)) => (header.to_owned(), rest),
            None => quoted(rest)?,
        };
        return rest.is_empty().then_some(Target::Header(header));
    }
    segments(text.strip_prefix("body")?).map(Target::Body)
}

/// Parses an expression of the grammar.
pub(crate) fn parse(expression: &str) -> Result<Target, EngineError> {
    target(expression).ok_or_else(|| EngineError::InvalidExpression {
        expression: expression.to_owned(),
    })
}

/// The text of a value: a string as it is, and other values as compact JSON.
pub(crate) fn value_text(value: &Value) -> Cow<'_, str> {
    match value {
        Value::String(text) => Cow::Borrowed(text),
        other => Cow::Owned(other.to_string()),
    }
}

impl<'a> ResponseValues<'a> {
    pub(crate) fn new(response: &'a ResponseModel) -> Self {
        Self {
            response,
            json: OnceCell::new(),
        }
    }

    /// The value that a target selects. `expression` identifies it in errors.
    pub(crate) fn get(
        &self,
        target: &Target,
        expression: &str,
    ) -> Result<Cow<'_, Value>, EngineError> {
        let expression = || expression.to_owned();
        let not_found = || EngineError::ValueNotFound {
            expression: expression(),
        };
        match target {
            Target::Status => Ok(Cow::Owned(self.response.status.into())),
            Target::ResponseTime => {
                let milliseconds = self.response.elapsed.as_millis();
                Ok(Cow::Owned(
                    u64::try_from(milliseconds).unwrap_or(u64::MAX).into(),
                ))
            }
            Target::Header(header) => {
                let header = header.to_lowercase();
                let values: Vec<&str> = self
                    .response
                    .headers
                    .iter()
                    .filter(|(name, _)| name.to_lowercase() == header)
                    .map(|(_, value)| value.as_str())
                    .collect();
                if values.is_empty() {
                    return Err(not_found());
                }
                Ok(Cow::Owned(Value::String(values.join(", "))))
            }
            Target::Body(path) => {
                // A body on disk stays on disk.
                let Some(bytes) = self.response.body.bytes() else {
                    return Err(EngineError::BodyExceedsRamLimit {
                        expression: expression(),
                    });
                };
                let json = self.json.get_or_init(|| {
                    // The JSON parser does not accept a byte order mark.
                    let text = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes);
                    serde_json::from_slice(text).ok()
                });
                let Some(json) = json else {
                    if path.is_empty() {
                        let text = String::from_utf8_lossy(bytes).into_owned();
                        return Ok(Cow::Owned(Value::String(text)));
                    }
                    return Err(EngineError::BodyNotJson {
                        expression: expression(),
                    });
                };
                path.iter()
                    .try_fold(json, |value, segment| match segment {
                        Segment::Key(key) => value.as_object()?.get(key),
                        Segment::Index(index) => value.as_array()?.get(*index),
                    })
                    .map(Cow::Borrowed)
                    .ok_or_else(not_found)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_grammar() {
        let key = |text: &str| Segment::Key(text.to_owned());
        assert_eq!(parse("res.status").unwrap(), Target::Status);
        assert_eq!(
            parse("res.headers.content-type").unwrap(),
            Target::Header("content-type".into())
        );
        assert_eq!(
            parse(r#"res.headers["X \"a\""]"#).unwrap(),
            Target::Header("X \"a\"".into())
        );
        assert_eq!(parse("res.body").unwrap(), Target::Body(Vec::new()));
        assert_eq!(
            parse(r#"res.body.items[0]["a.b"].$id"#).unwrap(),
            Target::Body(vec![
                key("items"),
                Segment::Index(0),
                key("a.b"),
                key("$id")
            ])
        );
    }

    #[test]
    fn rejects_other_text() {
        for text in [
            "res",
            "res.getStatus()",
            "res('items')",
            "res.headers",
            "res.headers.a.b",
            "res.bodyx",
            "res.body.",
            "res.body[-1]",
            "res.body[+1]",
            "res.body[\"a\"",
            "req.status",
        ] {
            let error = parse(text).unwrap_err();
            assert_eq!(error.key(), "error.expression.invalid", "{text}");
        }
    }
}
