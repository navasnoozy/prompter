# macOS release checklist

Prompter is not ready for public distribution merely because `tauri build` succeeds. A release owner must complete every item below on a clean checkout.

## One-time product decisions

- Finalize the bundle identifier before the first signed release. Changing it later changes macOS identity, Application Support location, Launch at Login identity, and Accessibility consent continuity.
- Approve a 1024×1024 source icon and regenerate a complete macOS iconset. The current `icon.icns` is incomplete.
- Choose and add the distribution license or EULA, provider non-affiliation wording, and generated third-party license notices after legal review.
- Choose a documented update channel. No in-app updater is currently configured.

## Functional release gate

1. Install Node 22.23.1 with npm 10.9.8 and Rust 1.88.0 as pinned by `.nvmrc`, `packageManager`, and `rust-toolchain.toml`; then run `npm ci` and `npm run check`.
2. Run `npm audit --audit-level=low` and a current RustSec `cargo audit --file src-tauri/Cargo.lock`. Resolve vulnerabilities and document the target relevance and disposition of every informational or unmaintained warning.
3. On clean macOS user profiles, authenticate to both providers and verify sign-in, sign-out, links that open in the same window and in a new window, prompt placement without submission and its refusal on any other website, selector failure handling, and WebView relaunch. Google can reject OAuth in embedded WebViews, so this is a mandatory gate rather than an automated assumption.
4. Exercise direct Accessibility selection and clipboard fallback with plain text, rich text, images, files, multiple pasteboard items, large data, a simultaneous external copy, permission denial/revocation, provider switching, red-close, and each of Command-Q, Dock Quit, menu-bar Quit, and logout during capture.
5. Verify VoiceOver, keyboard-only navigation, reduced motion, light/dark appearance, and the oldest supported macOS/WebKit release on real hardware or a VM.

## Universal signed build

Use the same Developer ID Application identity for every release so macOS preserves application identity and privacy grants.

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm run tauri build -- --target universal-apple-darwin
```

The self-signed `Prompter Dev` identity created by `npm run macos:cert` is for local development only and must never sign a release. No other Mac trusts it, it carries no Team Identifier, and it cannot be notarized. Confirm the signing identity before every release build.

Configure Tauri with `APPLE_SIGNING_IDENTITY` and either App Store Connect credentials (`APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`) or Apple ID notarization credentials (`APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`). Secrets belong in the CI secret store, never in the repository or logs.

The app contains no function names, which keeps it small. The build writes them beside it, once for each processor type, and they fit this build only. Keep both with every release, because nobody can read a crash report without them:

```bash
rm -rf src-tauri/target/universal-apple-darwin/release/bundle/crash-names
mkdir src-tauri/target/universal-apple-darwin/release/bundle/crash-names
cp -RL src-tauri/target/aarch64-apple-darwin/release/prompter.dSYM src-tauri/target/universal-apple-darwin/release/bundle/crash-names/arm64.dSYM
cp -RL src-tauri/target/x86_64-apple-darwin/release/prompter.dSYM src-tauri/target/universal-apple-darwin/release/bundle/crash-names/x86_64.dSYM
dwarfdump --uuid src-tauri/target/universal-apple-darwin/release/bundle/crash-names/*.dSYM src-tauri/target/universal-apple-darwin/release/bundle/macos/Prompter.app/Contents/MacOS/prompter
```

The last command must show the same UUID for the app and for the kept folder of each processor type.

## Artifact verification

Run the executable-policy checks against the app bundle, adapting paths to the versioned output:

```bash
lipo -archs src-tauri/target/universal-apple-darwin/release/bundle/macos/Prompter.app/Contents/MacOS/prompter
codesign --verify --deep --strict --verbose=2 src-tauri/target/universal-apple-darwin/release/bundle/macos/Prompter.app
spctl --assess --type execute --verbose=4 src-tauri/target/universal-apple-darwin/release/bundle/macos/Prompter.app
xcrun stapler validate src-tauri/target/universal-apple-darwin/release/bundle/macos/Prompter.app
```

Confirm that `codesign -dv --verbose=4` reports the expected TeamIdentifier, hardened-runtime flag, final bundle identifier, and Developer ID identity.

Quit Prompter, then check that the signed app starts, quietly as at login and as usual, loads its settings and opens a provider pane. CI does the same with an ad hoc signature:

```bash
scripts/check-app.sh src-tauri/target/universal-apple-darwin/release/bundle/macos/Prompter.app
```

With `--hands-on` as a second argument, the script also uses the app as a person would, as CI does: it closes a message, opens a dialog, switches the provider, closes the window and comes back, also in full screen, captures text from TextEdit, the Finder and Prompter itself, and quits. It takes over the keyboard and the clipboard meanwhile. The terminal needs the Accessibility permission, and macOS asks whether it may control System Events and the Finder.

`scripts/measure-app.sh` takes the same path and reports the size of the app, the time to start, and what its processes need. It needs the Accessibility permission as well, to close the window, and it fails if the app has grown past its limit.

Assess and validate the disk image with the artifact-policy checks intended for a DMG:

```bash
hdiutil verify src-tauri/target/universal-apple-darwin/release/bundle/dmg/Prompter_0.1.0_universal.dmg
spctl --assess --type open --context context:primary-signature --verbose=4 src-tauri/target/universal-apple-darwin/release/bundle/dmg/Prompter_0.1.0_universal.dmg
xcrun stapler validate src-tauri/target/universal-apple-darwin/release/bundle/dmg/Prompter_0.1.0_universal.dmg
hdiutil attach -readonly -nobrowse src-tauri/target/universal-apple-darwin/release/bundle/dmg/Prompter_0.1.0_universal.dmg
```

From the mounted volume, repeat `lipo`, `codesign`, `spctl --type execute`, and `stapler validate` against the contained app. Then drag it to Applications on a clean Mac, launch it through Finder, and repeat the functional smoke test from the installed path. Detach the mounted image after verification.

Generate and retain SHA-256 checksums, the folder `crash-names`, an SBOM, generated third-party license notices, release notes, test evidence, signer identity, notarization result, minimum macOS version, and both supported architectures. Where the publishing platform supports it, attach build provenance/attestation to the exact released artifacts. Never publish an ad-hoc-signed artifact as a production build.

## Reading a crash report

macOS keeps the reports in `~/Library/Logs/DiagnosticReports`, and the Console app shows them under Crash Reports. A line about Prompter's own code has two addresses, `0x104a5c3f4 0x104a50000 + 50164` for example: where the code was, and where the app began. Give both to `atos`, with the processor type from the report and the `crash-names` kept with that release:

```bash
atos -arch arm64 -o crash-names/arm64.dSYM -l 0x104a50000 0x104a5c3f4
```

It answers with the function, the file and the line. The report of an Intel Mac needs `x86_64` in both places.
