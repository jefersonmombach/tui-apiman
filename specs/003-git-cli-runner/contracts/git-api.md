# Contract: Git API of `apiman-core`

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Functions

```rust
// apiman_core::git
pub const DEFAULT_TIMEOUT: Duration;    // 120 seconds
pub const DEFAULT_OUTPUT_LIMIT: u64;    // 32 MiB

impl GitClient {
    pub fn new(target: impl Into<PathBuf>) -> Self;
    pub fn with_timeout(self, timeout: Duration) -> Self;
    pub fn with_output_limit(self, bytes: u64) -> Self;

    pub fn status(&self) -> Result<GitStatus, CoreError>;
    /// An empty list selects all changes.
    pub fn diff(&self, paths: &[PathBuf]) -> Result<String, CoreError>;
    /// An empty list does nothing.
    pub fn add(&self, paths: &[PathBuf]) -> Result<(), CoreError>;
    pub fn commit(&self, message: &str) -> Result<(), CoreError>;
    pub fn push(&self) -> Result<(), CoreError>;
    pub fn pull(&self) -> Result<(), CoreError>;
}
```

## Rules for the caller

- Each function blocks the thread. Do not call it in a render loop or on an async runtime thread.
- One operation can start more than one subprocess. The timeout applies to each subprocess.
- A relative path starts at the repository root. The paths of `GitStatus` work without a change.
- The paths and the diff text are untrusted. Sanitize them before terminal output.
- Bytes in the diff that are not UTF-8 become replacement characters.
- After `error.git.conflict`, call `status` to get the conflicted files. The pull stays active.

## Commands

Each command runs at the repository root. [R3](../research.md#r3-git-environment) defines the environment.

| Operation | Arguments after `git` |
|-----------|-----------------------|
| Repository check | `rev-parse --show-toplevel` with `LC_ALL=C`, in the target directory |
| Status | `--no-optional-locks status --porcelain=v1 -z --branch --untracked-files=all` |
| Diff | `--literal-pathspecs -c core.quotePath=false diff --no-color --no-ext-diff --no-textconv --src-prefix=a/ --dst-prefix=b/ <base> -- <paths>` |
| Add | `--literal-pathspecs add -A -- <paths>` |
| Commit | `commit --message=<message>` |
| Upstream | `config -z --get-regexp <branch and pull keys>` |
| Push | `push -- <remote> HEAD:<remote branch>` |
| Pull | `pull --no-edit`, with `--no-rebase` when the user has no pull setting |

- `<base>` is `HEAD`. Before the first commit, it is the identifier of the empty tree.
- Only diff and add use `--literal-pathspecs`, because this option also changes the environment of hooks.
- Add skips a path when its deletion is already staged and the status lists no untracked file at or below this path. The
  old path of a staged rename also has a staged deletion.

## Failure order

| Operation | Checks before the main command |
|-----------|--------------------------------|
| All | Program, target directory, and repository |
| Commit | Empty message, then conflicted files, then empty stage |
| Push and pull | Detached `HEAD`, then missing upstream |

A failed check changes nothing in the repository. An active merge can be committed with an empty stage.
