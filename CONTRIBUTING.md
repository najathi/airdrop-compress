# Contributing to Dropfold

Thanks for helping. Bug reports, documentation fixes, plugins and code are all welcome.

## Ways to contribute

- **Report a bug:** use the [bug report form](https://github.com/najathi/airdrop-compress/issues/new?template=bug_report.yml). Include your system, the app version and log lines (with private file names removed).
- **Suggest a feature:** use the [feature request form](https://github.com/najathi/airdrop-compress/issues/new?template=feature_request.yml).
- **Build a plugin:** see the [Plugin guide](docs/PLUGINS.md). You don't need to change the app.
- **Security issues:** please report them privately. See [SECURITY.md](SECURITY.md).

## Development

[Building](docs/RELEASING.md) explains how to run each app, and [Architecture](docs/ARCHITECTURE.md) how they fit together. Always use a separate profile, so your own files are untouched:

```bash
DROPFOLD_HOME=/tmp/dropfold DROPFOLD_WATCH=/tmp/dropfold-inbox cargo run -p dropfold
```

Before you open a pull request:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Guidelines

- **Originals are sacred.** Never change, move or delete a received file.
- **Files are untrusted.** They can come from strangers. New parsers belong in the core, where the worker process contains them.
- **One converter.** Anything that changes a result belongs in `crates/core`, so every platform gets it.
- **No shell.** Start other programs with fixed paths and argument lists.
- **Few dependencies.** Each one adds size and risk. Say in the pull request why it's needed.
- **Tests** for every fix and feature. They must never touch real user folders.
- **Docs.** Update `docs/` and `CHANGELOG.md` when behaviour changes. Only document what exists.

By contributing, you agree that your contributions are licensed under the [MIT licence](LICENSE).
