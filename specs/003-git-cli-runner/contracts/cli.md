# Contract: Command Line Interface

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Commands

```text
apiman                      Print the main help to stdout. Exit code 0.
apiman --help, -h           Print the main help to stdout. Exit code 0.
apiman --version, -V        Print "apiman <version>" to stdout. Exit code 0.
apiman run <target> [flags] Run a collection, a folder, or a request file.
apiman run --help           Print the run help to stdout. Exit code 0.
```

- The main help tells the user that the build has no terminal interface (FR-097).
- `--locale <code>` and `--no-color` are valid before and after `run`.
- The forms `--flag value` and `--flag=value` are equal. `--` ends the flags.
- When a flag with one value occurs again, the last value applies.

## Run flags

| Flag | Value | Effect |
|------|-------|--------|
| `--env` | name or path | Selects the environment |
| `--var` | `KEY=VALUE` | Overrides a variable. Repeat it for more variables. |
| `--env-file` | path | Loads an additional `.env` file |
| `--allow-env` | name | Permits one process variable. Repeat it for more variables. |
| `--stop-on-failure` | none | Stops after the first failure |
| `--timeout` | milliseconds, 1 or more | Sets the request timeout |
| `--max-redirects` | 0 or more | Sets the redirect limit |
| `--max-ram-bytes` | 0 or more | Sets the RAM limit of a response body |
| `--cacert` | path | Adds a CA file |
| `--ignore-default-trust-store` | none | Uses only the CA file. It needs `--cacert`. |
| `--client-cert` | path | Sets the client certificate. It needs `--client-key`. |
| `--client-key` | path | Sets the private key. It needs `--client-cert`. |
| `--no-proxy` | none | Ignores the proxy variables |
| `--insecure` | none | Turns off the certificate check and writes a warning |
| `--disable-cookies` | none | Turns off the cookie jar |
| `--reporter` | `text`, `json`, or `junit` | Selects the report format |
| `--reporter-skip-all-headers` | none | Omits all headers from the report |
| `--output` | path | Writes the report to a file |
| `--quiet` | none | Hides progress and warnings, except the warning of `--insecure` |

The help of `--var` recommends `--allow-env` or `--env-file` for secrets.

## Target rules

1. The target must exist. Otherwise, the exit code is 1.
2. The collection root is the nearest directory with an `opencollection.yml` file. The search goes up from the target.
3. Without that file, the target directory or the parent directory of the target file is the root.
4. The root directory runs the full collection. A different directory runs one folder.
5. A file must be a request of the collection index. Otherwise, the exit code is 1.

## Check order

1. Arguments: exit code 2 for each error
2. Files of the flags, and then the output path: exit code 1
3. Target and collection: exit code 1
4. Environment and `.env` files: exit code 1
5. The first request

Until step 5, stdout stays empty and no request starts.

## Streams

| Stream | Content |
|--------|---------|
| stdout | The report. For `--help` and `--version`, the requested text. |
| stderr | Progress, warnings, and errors, with one complete line for each message |

- With `--output`, stdout stays empty.
- `--quiet` hides progress and warnings. It does not hide errors or the warning of `--insecure`.
- The warnings of the report also go to stderr after the run.
- Data from files and servers is redacted and sanitized before output.
- Setup errors contain only paths, names, and line numbers. They never contain a variable value.

## Exit codes

| Code | Cause |
|------|-------|
| 0 | All steps passed, or the user asked for the help or the version. |
| 1 | A step failed, the run could not start, a signal cancelled the run, or a write failed. |
| 2 | An argument is not valid. |
| 130 | A second signal stopped the process immediately. |

## Text report

This example shows the layout. The labels come from the catalog.

```text
Collection: Login API

PASS  Login (auth/01-login.yml)
      200  35 ms
FAIL  Profile (auth/02-profile.yml)
      200  12 ms
      Assertion: res.body.name eq Ada
        Expected: Ada
        Actual: Bob
      Capture: userId
        The response has no value for res.body.id.
ERROR Orders (orders/list.yml)
      The connection to localhost port 8080 failed.
SKIP  Cleanup (cleanup.yml)

Steps: 4 total, 1 passed, 1 failed, 1 error, 0 cancelled, 1 skipped
Assertions: 5 total, 4 passed, 1 failed
Time: 58 ms
```

- The report shows only failed assertions and failed captures.
- It never shows response headers or response bodies.
- A failed assertion with an error message also shows that message. The message of `error.assertion.failed` is the
  exception, because the assertion lines already show its content.

## Progress

```text
[1/4] Login (auth/01-login.yml)
[1/4] PASS Login 35 ms
```

A skipped step has only the second line.

## Compile features

| Build | Features | Effect |
|-------|----------|--------|
| Default | `http` | HTTP and HTTPS requests |
| `--no-default-features` | none | Each step gives `error.engine.unregistered_protocol`. The exit code is 1. |
| `--no-default-features --features http` | `http` | The same as the default |
