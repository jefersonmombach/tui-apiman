# Contract: Translation Keys

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

All keys are in `crates/apiman-core/i18n/en.yml`. A test compares the code with the catalog (FR-065).

## Git errors

`CoreError::KEYS` contains these keys.

| Key | Arguments |
|-----|-----------|
| `error.git.program_not_found` | none |
| `error.git.not_a_repository` | `path` |
| `error.git.timeout` | `command`, `timeout_ms` |
| `error.git.conflict` | `count` |
| `error.git.empty_message` | none |
| `error.git.nothing_staged` | none |
| `error.git.detached_head` | none |
| `error.git.no_upstream` | `branch` |
| `error.git.output_limit` | `command`, `limit` |
| `error.git.unexpected_output` | `command` |
| `error.git.command_failed` | `command`, `code`, `detail` |

A target path that does not exist gives `error.file.not_found`.

## Usage errors (exit code 2)

| Key | Arguments |
|-----|-----------|
| `cli.usage.unknown_command` | none |
| `cli.usage.unknown_flag` | `flag` |
| `cli.usage.unexpected_argument` | none |
| `cli.usage.missing_target` | none |
| `cli.usage.missing_value` | `flag` |
| `cli.usage.unexpected_value` | `flag` |
| `cli.usage.invalid_value` | `flag` |
| `cli.usage.invalid_number` | `flag`, `minimum` |
| `cli.usage.invalid_variable` | `flag` |
| `cli.usage.invalid_name` | `flag` |
| `cli.usage.invalid_reporter` | `flag` |
| `cli.usage.requires` | `flag`, `required` |
| `cli.usage.hint` | none |

No usage error contains a value from the command line.

## Runtime errors (exit code 1)

| Key | Arguments |
|-----|-----------|
| `cli.error.prefix` | `message` |
| `cli.error.flag_file` | `flag`, `message` |
| `cli.error.not_a_file` | `path` |
| `cli.error.not_a_request` | `path` |
| `cli.error.no_requests` | `path` |
| `cli.error.write_report` | `detail` |
| `cli.error.runtime` | `detail` |

Other errors use the keys of `CoreError` and `EngineError`.

## Warnings

| Key | Arguments |
|-----|-----------|
| `cli.warning.prefix` | `message` |
| `cli.warning.insecure` | none |
| `cli.warning.unknown_locale` | `locale` |
| `cli.warning.cancelled` | none |

## Labels and help

| Prefix | Use |
|--------|-----|
| `cli.status.*` | `passed`, `failed`, `error`, `cancelled`, and `skipped` |
| `cli.report.*` | Labels and summary lines of the text report |
| `cli.progress.*` | Progress lines |
| `cli.help.*` | Usage lines, section titles, and the notice about the terminal interface |
| `cli.help.flag.*` | One key for each flag of the flag table |
| `cli.help.value.*` | One key for each value name |

The constant `KEYS` of `apiman-cli` contains the fixed keys. The flag table supplies the help keys of the flags.
