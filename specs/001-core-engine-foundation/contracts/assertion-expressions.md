# Contract: Assertion and Capture Expressions

**Plan**: [../plan.md](../plan.md)

Assertions and captures use the same path language. It contains no script code and no functions.

## Grammar

```text
expression = "res." target
target     = "status" | "responseTime" | "headers" header | "body" { segment }
header     = "." name | '["' text '"]'
segment    = "." name | "[" index "]" | '["' text '"]'
name       = one or more letters, digits, "_", "-", or "$"
index      = one or more digits
text       = characters with the escapes \" and \\
```

| Expression | Value |
|------------|-------|
| `res.status` | Status code as a number |
| `res.responseTime` | Elapsed time in milliseconds as a number |
| `res.headers.content-type` | Header text. Names have no case sensitivity. |
| `res.headers["X-Trace"]` | The same rule for a quoted name |
| `res.body` | JSON value, or the full text when the body is not JSON |
| `res.body.items[0].id` | A value inside a JSON body |

- If a header has repeated values, the engine joins them with a comma and a space.
- A body can start with a UTF-8 byte order mark. The engine ignores it when it reads the JSON.
- A path into a body that is not JSON gives `error.expression.body_not_json`.
- Each expression that starts with `res.body` fails when the body is on disk.
- All other text gives `error.expression.invalid`. Examples are `res.getStatus()` and `res('items')`.

## Expected value

The engine resolves variables in the `value` text. It then converts the text with the first matching rule:

1. Text in single, double, or backtick quotes is a string without the quotes.
2. `true` and `false` are booleans.
3. `null` is null.
4. A JSON number is a number.
5. All other text is a string.

For a header, the engine compares the text and does not convert it to a number for `eq` and `neq`.

## Operators

| Operator | Rule |
|----------|------|
| `eq`, `neq` | The types and the values are equal, or not equal. Numbers `1` and `1.0` are equal. |
| `gt`, `gte`, `lt`, `lte` | Both values are numbers. The engine converts a header to a number. |
| `contains`, `notContains` | A string contains the text, or an array contains the value. |
| `matches` | The regular expression finds a match in the string or number text. |
| `isDefined` | The path exists. The value can be null. The engine ignores the expected value. |

- `matches` accepts a pattern between two `/` characters. It removes them only when the text has both.
  Thus `^/users/` keeps its last `/`.
- An operator that gets an incorrect type gives a failed assertion.
- If the path does not exist, every operator except `isDefined` gives `error.expression.not_found`.
- An invalid pattern gives `error.assertion.invalid_pattern`.
- An unknown operator gives `error.assertion.unknown_operator`.

## Captures

- A string stays unchanged. A number, a boolean, and null become their JSON text.
- An object or an array becomes compact JSON text.
- A missing value gives a failed capture. The variable keeps its earlier value.
