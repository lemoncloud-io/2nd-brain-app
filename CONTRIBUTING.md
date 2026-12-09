# Contributing

Thanks for your interest in Doki. Issues and pull requests are welcome.

## Setup

Requirements: Node 22, pnpm 10, a Rust toolchain (`rust-toolchain.toml`), macOS (arm64) or Windows (x64).

```sh
pnpm install
pnpm dev   # tauri dev
```

## Before opening a pull request

Run the same checks CI runs (`.github/workflows/ci.yml` and `rust.yml`):

```sh
pnpm lint
pnpm typecheck
pnpm test
pnpm build:web
pnpm test:e2e
cargo test --workspace
```

- Branch from `main` and open the pull request against `main`.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/) with an English subject,
  e.g. `fix(chat): keep scroll position after reply`.
- Screen text lives in the i18n dictionaries (`src/shared/i18n/ko`, `src/shared/i18n/en`), not in components.
  `pnpm lint` fails on stray Korean literals.
- When a change alters a feature, update the matching line in `README.md § Features` and `README.ko.md § 기능` in the same pull request.

If you use Claude Code, the shared settings and project skills live in `.claude/` — run `/doki-setup` first,
`/doki-check` before committing and `/doki-pr` to open the pull request (`CLAUDE.md § Claude Code 하네스`).

Architecture notes, test infrastructure and wording rules are in [`CLAUDE.md`](CLAUDE.md),
design rules in [`DESIGN.md`](DESIGN.md), and past design decisions in [`docs/decisions/`](docs/decisions).

## License

By contributing, you agree that your contributions are licensed under the [Apache License 2.0](LICENSE).
