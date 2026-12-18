# Contributing

## Commits

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) for commit messages
and pull request titles (squash merges use the PR title as the commit message):

```
<type>(<optional scope>): <summary>
```

Common types:

- `feat`: a new feature
- `fix`: a bug fix
- `docs`: documentation only
- `refactor`: a code change that neither fixes a bug nor adds a feature
- `perf`: a performance improvement
- `test`: adding or fixing tests
- `build`: dependencies, Cargo or toolchain changes
- `ci`: GitHub Actions changes
- `chore`: anything else that doesn't touch the app

Examples:

```
feat(tray): add a Show in Start menu toggle
fix(ui): swap the header for the add row instantly
build: bump Rune to the latest dev revision
```

Mark breaking changes with `!` after the type (`feat!: ...`) or a `BREAKING CHANGE:` footer.

## Before opening a pull request

```
cargo test
cargo build --release
```

CI runs both on Windows for every pull request and uploads the built `.exe` as an artifact.
See the [README](README.md) for headless snapshot renders of the popover.
