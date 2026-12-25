# Prompter

macOS-only Tauri 2 desktop app: Rust in `src-tauri/`, React 19 and TypeScript in `src/`.
Read `README.md` for the architecture and `SECURITY.md` before changing any security boundary.

This is the single instruction file for every AI coding tool. `CLAUDE.md` only imports it, so edit
this file. Shared skills live in `.agents/skills/`; `.claude/skills/` holds links to them.

## Git

- Work directly on `main`: commit and push there, even if the session starts on or suggests
  another branch.
- Ask the owner before creating or using any other branch or worktree.

## Versions

- Rust 1.88.0, edition 2021. Do not use newer language or library features.
- Tauri 2.11.x with the `unstable` feature, for several webviews in one window. The online docs
  describe newer releases, so check APIs against the version in `src-tauri/Cargo.lock`.
- Node 22.23.1 and npm 10.9.8: run `nvm use` first. npm 10 crashes with `edgesOut` when it updates
  Vitest. Update `vitest` and `@vitest/coverage-v8` together, resolve the lock file with
  `npx npm@11 install --package-lock-only`, then confirm it with `npm ci`.

## Checks

- On a Mac, run `npm run check`. It covers versions, frontend tests, lint, build, and Rust format,
  clippy and tests.
- On Linux, including cloud sessions, the Rust tests and the app cannot run. Run
  `npm run check:versions`, `npm test`, `npm run lint`, `npm run build` and
  `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, then lint the macOS code
  (after the build, because it needs `dist/`):

  ```bash
  rustup target add aarch64-apple-darwin
  CC_aarch64_apple_darwin=clang AR_aarch64_apple_darwin=llvm-ar cargo clippy --locked --target aarch64-apple-darwin --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
  ```

- CI runs the Rust tests and builds the app on macOS for every push to `main`. Say plainly which
  checks have not run.

## Rust rules that override `rust-best-practices`

- Keep recovering poisoned locks with `unwrap_or_else(|poisoned| poisoned.into_inner())`. It is
  deliberate: one crashed thread must not take the whole app down. Do not replace it with
  `expect` or `unwrap`.
