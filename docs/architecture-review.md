# Architecture review, December 2026

This records what an audit of Prompter found, what was decided and why. The work itself is planned
and tracked in [implementation-plan.md](implementation-plan.md). `README.md` describes the
architecture as it is now, and `SECURITY.md` the security boundaries.

Line numbers, and *Today* in the decisions, refer to commit `d523ca6`, the state that was audited.

## What was covered

Read in full: all Rust source, `fill_prompt.js`, capabilities, permissions, entitlements, build and
CI configuration, scripts, all frontend source and styles, and every document in the repository.
Tests were read where a finding depended on them, and all of them were run.

Checked by running code: the frontend, in Chromium with a fake native layer. That is how the
findings marked *reproduced* were confirmed.

Not covered: the app was not run on a Mac during the audit. Statements about AppKit, WebKit and
macOS permissions come from source code and Apple's documentation, and say so.

## Overall

Prompter is in good shape for its size. The hard parts were done carefully, and most of them should
stay as they are. The problems cluster in four places: provider state kept in two objects, settings
writes on the main thread, frontend modules that depend on each other in circles, and interface
states that no test covered.

### Keep as it is

| Part | Why it is right |
|---|---|
| Child webviews in one window, on Tauri 2.11 with `unstable` | It is a deliberate constraint, and the panes need real cookies and real focus. |
| Window frame in logical points (`window_geometry.rs`) | It survives displays with different scales, which the official plugin does not. |
| Pane position stored as insets (`provider/placement.rs`) | AppKit keeps the pane right during a resize without waiting for the frontend. |
| Quit guard (`platform/system_quit.rs`) and its real-app test | It covers quits that Tauri never reports. |
| Command manifest plus the capability test | One list drives the handlers, the build and the permission check. |
| Atomic settings writes with a backup, a session and a revision per key | Late or repeated saves cannot restore old data. |
| Clipboard transaction behind `CaptureBackend` | Each check stops a different way to lose the user's clipboard, and a fake can test it. |
| Shortcut changes with rollback | A rejected shortcut never leaves the user without one. |
| Navigation state ordered by generation and revision | Events and snapshots can arrive in any order. |
| Capture results queued until the frontend confirms them | A capture made while the window is hidden is not lost. |
| Host checks in Rust and again inside the page | The page can change between the two. |
| Small Zustand stores with narrow selectors | State has one owner per feature, and nothing is passed down through props. |

## Findings

Severity: **high** can lose user data or breaks a main feature, **medium** misleads the user or makes
change risky, **low** is small or cosmetic. The slice numbers refer to the implementation plan.

### Verified defects

| ID | Finding | Evidence | Severity | Slice |
|---|---|---|---|---|
| D1 | Quick Capture waits only for ⌘ and ⇧ to be released, but accepts shortcuts with ⌃ and ⌥. With ⌥ still held, the copy it sends is not ⌘C. | `quick_capture/macos.rs:194`, `quick_capture/shortcut.rs:39` | high | 4 |
| D2 | An empty Accessibility answer is treated as final. VS Code publishes an empty value for selections of 500 characters or more on macOS, so capturing a long selection there fails with "not readable as text". | `quick_capture/service.rs:92`, source [12] | high | 4 |
| D3 | Settings can open on top of the instruction editor when a capture fails for a missing permission. One Escape then closes both, and the draft is gone. *Reproduced.* | `App.tsx:41-47`, `ModalBackdrop.tsx:37` | high | 7 |
| D4 | Stored instructions the app cannot read are replaced by defaults, or dropped one by one, without a word. The next save overwrites them for good. | `bootstrap.ts:50-52`, `instructions/storage.ts:65,93`, `instructions/store.ts:38` | high | 3 |
| D5 | With macOS in dark mode and Prompter set to Light, half of the interface follows macOS. The status bar is dark text on near-black. After choosing a theme there is no way back to following macOS. *Reproduced.* | `foundation.css:93-125`, `theme.css`, `bootstrap.ts:32` | medium | 9 |
| D6 | A placement can only be cancelled once its request was sent. During the steps before that, up to 25 seconds, opening a dialog cancels nothing: the pane can come back over the dialog, and the progress message can stay forever. | `providers/placement.ts:89-91`, `:231` | medium | 8 |
| D7 | After a mouse click, the shortcut recorder has no focus, because WebKit does not focus a clicked button. Clicking elsewhere never ends the recording, so it keeps swallowing what the user types. | `ShortcutRecorder.tsx:90-95`, sources [9] and [10] | medium | 8 |
| D8 | The sidebar says Quick Capture is ready while Accessibility permission is missing, when every capture fails. | `InstructionSidebar.tsx:29-35` | medium | 7 |
| D9 | In the instruction editor, Escape and Close discard edits without asking, a double click on Delete deletes at once, and Escape during text composition (Japanese, Chinese and other input methods) closes the dialog. | `InstructionEditorDialog.tsx:79,154,170`, `ModalBackdrop.tsx:37`, source [11] | medium | 8 |
| D10 | The menu-bar item always shows ⌘ ⇧ P, also after the shortcut was changed. | `app_lifecycle/tray.rs:33` | medium | 4 |
| D11 | Recovery from poisoned locks contradicts the project rule in nine places: some report an error, some skip the update silently. | `provider/commands.rs:55-61,115,127,151,168`, `provider/navigation.rs:108`, `settings.rs:67`, `quick_capture/mod.rs:105` | medium | 2, 3, 4 |
| D12 | Left over: a permission file for a command that no longer exists, four `event=trace` log lines, six outdated schemas and five unused index files. | `permissions/autogenerated/probe_dom_metrics.toml`, `provider/commands.rs:234,236,343,364`, `shared/schemas.ts:91-146`, `src/features/*/index.ts` | low | 1 |
| D13 | Documentation that is not true: settings migration from localStorage, a browser control that expands on hover, option names that differ from the interface, and a comment saying unknown settings keys are dropped when the whole save is refused. | `README.md:9,12,20,75`, `settingsGateway.ts:6` | low | 1 |
| D14 | Small interface faults: four text colours below the 4.5:1 contrast minimum (3.36, 4.34, 3.00 and 3.18), a label on an element that cannot carry one, and a check for `SVG` that never matches in HTML. | `dialogs.css:170,274`, `providers.css:183`, `StatusBar.tsx:17`, `newChat.ts:335` | low | 8, 9 |

### Verified architectural weaknesses

| ID | Finding | Evidence | Severity | Slice |
|---|---|---|---|---|
| W1 | A pane's generation and loading state are kept twice, in `ProviderLifecycle` and `ProviderNavigationCoordinator`, behind two locks. Every change must update both, and a reader between the two updates sees them disagree. | `provider/commands.rs:35-175`, `provider/navigation.rs:101-218,240-269` | medium | 2 |
| W2 | Loading and saving settings runs on the main thread. One save asks the disk for up to three full flushes (`F_FULLFSYNC`), and selecting an instruction is a save. The window, and the page in it, wait. | `settings.rs:116,139,394,404,413`, sources [1] and [2] | medium | 3 |
| W3 | If the settings file and its backup are both damaged, every save is refused at every launch until the user finds and deletes the file. If only the main file is damaged, the next save overwrites it without a trace. | `settings.rs:268-293,398-411` | high | 3 |
| W4 | `place_prompt` shows the pane and moves the keyboard focus into it before the request can still be refused. | `provider/commands.rs:501-508` | low | 2 |
| W5 | `shared` imports from `features`, and the features import each other in circles (instructions and providers, Quick Capture and settings). Nothing states which direction is allowed. | `shared/bootstrap.ts:1-17`, `shared/useAppShortcuts.ts:3-6`, `InstructionSidebar.tsx:2-10`, `quickCapture/store.ts:3` | medium | 7 |
| W6 | Both sides of the native interface are kept in step only by comments. The outdated schemas in D12 describe version 1 of a contract that is at version 3, and nothing noticed. | `shared/schemas.ts:91-146`, `quick_capture/model.rs:3` | medium | 7 |
| W7 | Four Objective-C calls bypass the typed bindings, so the compiler cannot check them. Typed versions exist. | `platform/macos.rs:63-68,97` | low | 5 |
| W8 | The app asks for three hardened-runtime exceptions it does not need, and its content policy allows inline styles it does not use. | `entitlements.mac.plist`, `tauri.conf.json:28`, sources [3] to [6] | medium | 5 |
| W9 | 21 `unsafe` blocks do not say why they are safe, or say it in the wrong place, although the project requires it. Nothing checks the rule. | `quick_capture/macos.rs` (18), `platform/macos.rs:57,90`, `platform/webview_navigation.rs:360`; Clippy's `undocumented_unsafe_blocks` | low | 5 |

### Potential risks

| ID | Finding | Handling |
|---|---|---|
| R1 | Prompter sets no time limit for Accessibility calls. An app that hangs can hold a capture, and with it a quit, for as long as macOS allows. | Limit added in slice 4. |
| R2 | The panic hook writes formatted panic messages to the log. A message from a library can contain the text it was working on, which the privacy promise rules out. No such case is known. | Closed in slice 5. |
| R3 | Nothing checks that the packaged app starts. A mistake in a permission, an entitlement or the packaging would reach a release. | CI start-up check in slice 6. |
| R4 | macOS 15.4 introduced a permission for reading the clipboard from code. The clipboard fallback could then show a macOS question. | macOS 26.7 does not ask: a capture that has to copy works in CI without any permission for the clipboard. The versions of macOS 15 from 15.4 on were not tried. |
| R5 | The app said it supports macOS 10.15, but its window stays empty there. *Reproduced* in a browser without the functions that this WebKit lacks. Found during slice 10. | Closed by decision 12. No test runs on macOS 11, so it needs a try before a release. |
| R6 | Tauri 2.11 keeps one reference to the native view for each `with_webview` call, so a closed pane stays in memory. Prompter closes a pane only when its setup failed, so nothing builds up. Found during slice 5. | Open. Tauri 2.12 fixed it. Releasing the reference by hand would crash the app after that update. |

## Decisions

*Necessary* fixes a verified problem. *Optional* is an improvement that was judged worth its cost.

### 1. One registry owns the state of the provider panes (necessary: W1, W4, D11)

- **Problem.** The same facts live in two objects, each with its own lock and its own rules for
  failure.
- **Today.** `ProviderLifecycle` holds the pending request, the generation and the loading flag.
  `ProviderNavigationCoordinator` holds the generation, the revision and the full navigation state.
- **Alternatives.** Keep both and add a wrapper that updates them together: the duplicate remains.
  `RwLock` instead of `Mutex`: reads are rare and take nanoseconds, so it adds rules without a gain.
  An actor with a channel: more machinery than a map of two entries deserves.
- **Choice.** One `ProviderPanes` with one ordinary `Mutex` around a plain state machine. A pane that
  was closed has no navigation state and no pending request, because the type has no room for them.
- **Why.** One lock makes "which page is this, is it loading, who is waiting" one question. Tauri and
  Tokio both recommend the ordinary mutex when no lock is held across an `await` [7].
- **Trade-offs.** The module that serves navigation and the one that serves placement now share a type.
- **Risks.** Changing the order in which a pane is closed. The order stays, and the tests move along.
- **Migration.** None. Generation numbers grow from 32 to 64 bits, which also removes the code for
  running out of them.

### 2. Settings are read and written away from the main thread (necessary: W2)

- **Problem.** A save blocks the window until the disk confirms up to three flushes.
- **Today.** Commands without `async`, which Tauri runs on the main thread [1].
- **Alternatives.** Fewer flushes: faster, but a power cut could then lose a save. A writer thread with
  a queue: ordered, but the frontend would no longer learn whether a save worked.
- **Choice.** Asynchronous commands that do the file work in `spawn_blocking`. The existing lock and
  the revision per key keep late saves from winning. Quitting takes the same lock, so a save that has
  started always finishes.
- **Why.** It is the smallest change, and the ordering rules it needs already exist.
- **Trade-offs.** Two saves can run in any order. That is what the revisions are for.
- **Risks.** A save that has not started when the app quits is lost, as it was before.
- **Migration.** None. The file does not change.

### 3. Prompter never overwrites data it could not read (necessary: W3, D4)

- **Problem.** Damaged settings either block every save forever or disappear at the next one.
  Instructions and New chat settings the app does not understand disappear the same way.
- **Today.** The backup is used when the main file fails for any reason, and the main file is then
  replaced.
- **Alternatives.** Refuse to save until the user repairs the file: safe, but it leaves someone who
  cannot do that with a broken app. Replace it and only log: that is the problem. A native command that
  copies the file whenever the frontend asks: one more command, and a copy at every launch.
- **Choice.** Two rules. A file that can be read but makes no sense is **renamed** to
  `settings.damaged-1.json` (the next free number) before anything is written, and the interface says
  so and names it. A file that cannot be read at all is **left alone**, and saving is refused.
  Instructions that cannot be read are kept in the settings file under `unreadablePresets`, in the same
  atomic write that replaces them, and New chat settings under `unreadableNewChatOverrides`.
- **Why.** Each side keeps what it is responsible for: Rust owns the file, the frontend owns the format
  of what is in it. Neither can destroy what it does not understand.
- **Trade-offs.** A main file that cannot be opened is no longer replaced from the backup. The user sees
  an error instead of silently getting older settings.
- **Risks.** Renaming a healthy file by mistake. Only content that was read completely and failed to
  parse counts as damaged, and each case has a test.
- **Migration.** None. Files written by earlier versions are read unchanged.

### 4. macOS decides the appearance (necessary: D5)

- **Problem.** Two mechanisms style the interface, the system setting and a CSS class, and they can
  disagree. Provider pages follow only the first.
- **Today.** Light or Dark, stored after the first choice. The system setting is read once at start.
- **Alternatives.** Keep the class and remove the media queries: the title bar, menus, native controls
  and provider pages would still follow macOS. Remove the choice, which Apple recommends [8]: it would
  take away something users already set. Let the frontend apply the choice at start: the window is shown
  before that code runs, so it would flash.
- **Choice.** Three options: System, Light and Dark. The choice sets the appearance of the application
  itself through Tauri's `set_theme`. Rust applies it before the window appears. Styles only use
  `prefers-color-scheme`, and every colour that changes is a variable defined in one place.
- **Why.** WebKit takes `prefers-color-scheme` from the appearance of the application, so one switch
  reaches the interface, the title bar, the menus and the provider pages.
- **Trade-offs.** ChatGPT and Gemini follow Prompter's choice when they are set to "System". That is
  consistent, but new.
- **Risks.** The chain was read in source, not seen. A test that runs a real app on macOS covers it.
- **Migration.** None. A stored `light` or `dark` keeps its meaning. No stored value means System,
  which is how it already behaves.

### 5. The window has one place for a dialog (necessary: D3)

- **Problem.** Two stores each decide whether their dialog is open, and three other modules have to
  know all of them.
- **Alternatives.** Close the topmost dialog only: the editor would still sit under Settings, where the
  user cannot see it. The HTML `<dialog>` element: it manages a stack, but needs Safari 15.4.
- **Choice.** One small store that holds the open dialog, or none. A capture that fails for a missing
  permission opens Settings only when no dialog is open. The message is shown either way.
- **Why.** Two dialogs at once become impossible to express, and hiding the pane needs one question
  instead of a list that every new dialog must join.
- **Trade-offs, risks, migration.** The store has to name the dialogs of all features. Nothing is
  stored on disk.

### 6. Frontend modules depend in one direction (necessary: W5)

- **Choice.** `app` composes, `features` implement, `shared` knows neither. Among the features,
  `instructions`, `quickCapture` and `lifecycle` stand alone, `providers` may use them, and `settings`
  may use all. ESLint enforces it. The sidebar moves to `app`, because it puts four features together.
- **Alternatives.** A package per feature: too much for 6,000 lines. Only writing the rule down: that is
  what happened to the native contracts.
- **Why.** The order already exists in the design. Six imports break it.
- **Trade-offs, risks, migration.** Files move, so their history needs `git log --follow`.

### 7. Both sides of the native interface are tested against one file (necessary: W6)

- **Choice.** `contracts/ipc.json` lists the settings keys and error codes, and has one example of each
  command's arguments and of each payload. Rust tests check that Rust takes these arguments and produces
  exactly these payloads. Frontend tests check that the frontend sends and accepts them. Each feature
  keeps its own Zod schemas next to its gateway.
- **Alternatives.** Generated types (`specta`, `ts-rs`): a build step and a dependency, and generated
  types still do not check a value that arrives at run time. The Zod schemas do.
- **Why.** The file adds nothing to the app. A change on one side alone fails a test.
- **Trade-offs, risks, migration.** A new command or payload needs an example. The file does not say
  which reply belongs to which command; the schemas check that when a reply arrives. No contract changes
  shape because of it.

### 8. An empty Accessibility answer means "unknown" (necessary: D1, D2; R1)

- **Problem.** "Nothing selected" [13] and "this editor hides long selections" [12] look the same.
- **Alternatives.** Compare the length of the selected range: VS Code empties that too. A list of
  known editors: it would never be complete.
- **Choice.** An empty answer continues with the guarded copy, like a missing one. An answer that is
  only spaces is still a selection without text. Every Accessibility call gets a limit of three seconds,
  and an app that does not answer in time ends the capture before anything is copied.
- **Trade-offs.** With nothing selected, the answer takes 1.5 seconds longer, and the message becomes
  "Nothing was copied. Select some text", which is the better one. Editors that copy the whole line when
  nothing is selected will do so.
- **Risks.** Nothing can be captured from an app that stays busy for longer. The message says so.
- **Migration.** None.

### 9. Least privilege and explained `unsafe` (necessary: W7, W8, W9; R2)

- **Choice.** All three entitlements go. The content policy allows only Prompter's own styles, and
  `form-action 'none'` is added. Zod no longer tries to compile its schemas, which the policy refused at
  every start. AppKit calls use the typed bindings. The log keeps where a panic
  happened, and its message only when that is a fixed text from the source code. A Clippy lint requires
  a safety comment on every `unsafe` block.
- **Why.** WebKit runs page scripts in its own process, which carries its own JIT entitlement [3].
  Apple warns that `allow-unsigned-executable-memory` exposes an app to memory-safety attacks [5].
  Prompter sends no Apple Events: launch at login uses a launch agent. Tauri's documentation says
  `'unsafe-inline'` has no effect in a built app, but its source shows that this is only so when the
  page contains a `<style>` element [4]. Prompter's does not, so today the exception is in force.
- **Alternatives.** Keep them in case they are needed: they were added by assumption, and one of the
  three comments is wrong.
- **Risks.** Entitlements only matter in a signed build. The CI start-up check runs one.

### 10. CI starts the packaged app and captures text with it (optional: R3)

- **Choice.** CI signs the app ad hoc, which turns on the hardened runtime, and starts it with saved
  settings of its own: first quietly, as at login, where no provider page may load before the window is
  opened, and then as usual. Each time it waits until the log shows that the interface has loaded the
  settings and that the saved provider is in its place, and the second time also that the native side has
  applied them. After that, it uses the app as a person would. It closes a message, so that the interface
  leaves more room for the page, opens and closes a dialog, switches to the other provider, and closes the
  window and comes back. Each time it asks macOS whether exactly one page is shown, in the room left for it,
  and none while the dialog is open. It also selects text in other apps, presses the shortcut and reads what
  arrives in Prompter's text box. GitHub's machines allow this [20].
- **Alternatives.** A WebDriver suite: Tauri has no driver for WKWebView on macOS. A manual checklist:
  it exists in `RELEASING.md`, and stays.
- **Why.** One check covers permissions, entitlements, start-up order and pane creation, on a real Mac,
  at every push. It cannot judge the content policy: Tauri always allows the app's own scripts, and uses
  another channel when the policy blocks native commands. Nothing else runs the native half of Quick
  Capture, and the first try found a fault that no review had seen: ⌘ stayed pressed after a copy [19].
- **Trade-offs.** About a minute of CI time, and a dependency on the wording of the log lines it reads.

### 11. Toolchain policy (optional)

- **Rust.** Stays at 1.88.0, edition 2021. `rust-version` and the pinned toolchain are the same number
  on purpose: Prompter is an application, nobody builds it with another compiler, and one version means
  CI and developers see the same lints. Raise both together, when a dependency or a security fix needs it.
- **Tauri.** Stays at 2.11 by decision. The pin held only the package called `tauri`. The code for several
  webviews is in the packages behind it, and a plain `cargo update` would have moved those to 2.12. The
  version check now covers them. Cargo also prefers versions that work with the project's Rust version
  [21], so such an update leaves Tauri alone, and the code still compiles after it.
- **TypeScript.** From 5.8.3 to 6.0.3. TypeScript only fixes bugs in its newest releases. The only change
  the code needs comes from version 6 no longer adding Node's types to every file, which is right for
  code that runs in a browser. The app, the tests and the build tools therefore have one configuration
  each, as in Vite's own template [17]. TypeScript 7 is not possible yet: `typescript-eslint` 8.77
  requires a version below 6.1.
- **Lint.** `noUncheckedIndexedAccess` and type-aware ESLint rules are turned on. They found no fault in
  the application code, and they catch forgotten promises, which this code has many chances to forget.
- **Not upgraded.** Vite 8, Vitest 5, `plugin-react` 6 and jsdom 31 are new major versions with no fix or
  feature Prompter needs. `npm audit` and `cargo audit` report no vulnerability.

### 12. macOS 11 is the oldest supported version (necessary: R5)

- **Problem.** The app said it runs on macOS 10.15. Zod calls `BigInt` while it loads, and WebKit has that
  only since Safari 14 [14]. Every version of macOS 10.15 has the WebKit of Safari 13 [15], so the window
  stays empty.
- **Alternatives.** Zod's small variant, or a stand-in for `BigInt`, lets the interface start. That alone
  helps nobody: users report that ChatGPT fails even with Safari 15.6 [16].
- **Choice.** macOS 11 is the minimum. Vite builds for Safari 14, and the compiler accepts only functions
  from ES2020 in the app's own code.
- **Why.** On an older version, macOS now says why the app does not open. The interface was tried without
  any function that is newer than Safari 14.0: it starts, saves settings and creates an instruction.
- **Trade-offs.** None known. No version was ever released, and none since Zod was added opened there.
- **Risks.** ChatGPT and Gemini may need a newer macOS. Only a try on such a Mac can tell.
- **Migration.** None.

### 13. Prompter takes only what it uses (optional)

- **Problem.** Nothing was broken. But the app took 20.5 MB on the disk. And on GitHub's Apple-silicon Macs,
  the interface was on the screen only 1.2 seconds after it had its settings.
- **Choice: a smaller app.** The release is optimised for size, over all packages at once, and a separate
  file keeps the names of its functions [22]. Tauri leaves out its own commands that no capability allows,
  and the code that grants permissions while the app runs, which Prompter never does. Zod's small variant
  checks the same rules with less code.
- **Choice: less to draw.** The sidebar's gradients reach under its border. They used to end there, and
  WebKit repeated them to fill it. For that it drew each one into a picture as large as the sidebar, and the
  frame waited until the graphics processor had returned it [23]. The symbols of ChatGPT and Gemini are
  drawings now. The interface's font does not have the two characters they were, and WebKit opened up to 36
  others to find them.
- **Why.** The app takes 7.1 MB instead of 20.5, and its disk image 3.5 MB instead of 7.2. Both versions
  were started in turns on GitHub's Macs, at least 32 times each. Once the settings are there, it takes:

  | | Until the interface is on the screen | Until the provider page opens |
  |---|---|---|
  | Apple silicon, drawing in a process of its own | 0.3 s instead of 1.2 | 0.4 s, as before |
  | Apple silicon, drawing in the page's process | 0.3 s instead of 1.2 | 0.4 s instead of 1.3 |
  | Intel, drawing in a process of its own | 0.04 s less | 0.04 s less |

  WebKit draws in a process of its own from macOS 14 on, if the Mac has four cores or more [25]. GitHub's
  Apple-silicon Macs have three, so the first row was measured with that setting switched on for the trial.
  All of these Macs are virtual machines. How much a real one gains has not been measured. A start also takes
  0.1 to 0.2 seconds less processor time. Memory stayed the same: less than 100 MB for Prompter, and about
  200 MB for ChatGPT's page. So did the time that Quick Capture takes.
- **Trade-offs.** A release build takes about a minute longer, and the file with the names must be kept
  with each release. Three details look different, by a pixel or two. The right edge of the sidebar has no
  violet glow near the top any more, which came from the repeated gradient. The two symbols sit in the
  middle of their badges, and the star of the opening screen is level with its text.
- **Risks.** None known.
- **Migration.** None.

### 14. The provider's page loads while the interface starts (optional)

- **Problem.** Nothing was broken. But the provider's page is what a start waits for, and it began to load
  last: the window came first, then the interface, and only then the page, 1.3 to 2.2 seconds after the
  start on GitHub's Macs.
- **Choice.** The native side opens the page of the saved provider as soon as the window is shown. The pane
  waits 20,000 points left of the window, in the size it will most likely get, until the interface has a
  place for it. After a quiet start at login no page loads until the window is opened, as before. If the
  early start fails, the interface opens the page, also as before. And the interface leaves the pane alone
  until it hears that the window has been shown. Before, it hid it.
- **Why.** Neither needs the other, so they can load at the same time. Both versions were started in turns
  on the same Macs, at least 67 times each. With ChatGPT, it takes from the start:

  | | Until Prompter opens the page | Until the page shows something | Until its text box can be used | Until the interface is on the screen |
  |---|---|---|---|---|
  | Apple silicon, drawing in a process of its own | 0.7 s instead of 2.2 | 2.3 s instead of 2.8 | 2.3 s instead of 2.9 | 2.2 s, as before |
  | Apple silicon, drawing in the page's process | 0.6 s instead of 2.0 | 2.1 s instead of 2.6 | 2.0 s instead of 2.5 | 2.0 s, as before |
  | Intel, drawing in a process of its own | 0.8 s instead of 1.3 | 1.9 s instead of 2.1 | 1.9 s instead of 2.1 | 1.5 s, which is 0.1 later |

  Gemini was tried less often. Its text box could be used 0.5 seconds sooner on Apple silicon, in 28 pairs
  of starts, and 0.2 seconds sooner on Intel, in 46. Memory stayed the same. So did the processor time of a
  start, very nearly: 0.3 seconds less on Apple silicon, and 0.1 seconds more on Intel, of about 6 each.
  Both are at the edge of the spread. Each page had been opened once before, so its files were in the
  cache as in everyday use, but nobody was signed in. As in decision 13, all of these Macs are virtual
  machines.
- **Alternatives.** Three other moments were tried, on some of these Macs. When the interface has its
  settings: the text box could be used 0.2 seconds later than with the choice, and the interface appeared
  0.1 seconds sooner on Intel, while no difference could be told from the spread on Apple silicon. Before
  the interface may load, and when its page arrives: neither was faster. A pane that is hidden meanwhile:
  its timers and its drawing would wait, but it would take the processor from the interface all the same,
  because WebKit gives a load that the app starts the priority of the foreground [26]. A pane in its place
  from the start: it would cover the message when the interface cannot start.
- **Trade-offs.** The interface now shares the processor with the page. On Intel it is on the screen 0.1
  seconds later than before. On Apple silicon, no difference can be told from the spread. But Prompter is of
  use only when both are there, and that is sooner on all of them. Four numbers in `provider/geometry.rs`
  say where the pane will most likely be. If the layout changes, the page only has to be laid out once more.
- **Risks.** It relies on WebKit not asking where in its window a view is [27]. A test on macOS checks this
  at every push. If it changed, the page would load as slowly as a hidden one until the interface shows it.
- **Migration.** None.

### 15. The interface reports distances, through one command (necessary)

- **Problem.** The interface measured the pane's place in its own page, and the native side compared it with
  the window a moment later. If the window had become smaller in between, the place did not fit. It was
  refused, and the provider's page did not open. This happened after a quiet start at login, if the window
  was too large for the screen when it was opened: on a small screen while no size was saved yet, or when a
  larger display was gone. macOS makes such a window smaller at the moment it is shown. On GitHub's Intel
  Macs, with a window of the default size and a simulated screen of 1024 × 768 points, the page stayed away
  in 5 of 8 starts. Besides, two commands carried the layout. One runs at once on the main thread, the other
  in a task. So an older layout could arrive after a newer one, and the pane kept to it.
- **Choice.** The interface reports how far the pane's place is from the four edges of its page, all from
  one layout. Only the command that runs at once carries them. The native side keeps the distances, and
  works out the pane's frame from the window as it is at that moment. It does the same for a pane that is
  still being created. A refresh on the main thread follows every change, because nothing can come between
  measuring and placing there. The interface asks for the pane once each time it is to be shown, and again
  only after a refusal or before it places a prompt. Showing and hiding a pane has to wait while one is
  being created, so it runs in a task, and such calls can overtake each other. The interface therefore
  repeats the call until nothing has changed during it. That leaves the last word to the newest state.
  Placing a prompt only gives the pane the keyboard. It no longer shows it, because that call could come
  last as well.
- **Why.** The style sheets fix these distances, so they are the same before and after the window changes
  its size, and no report is refused any more for that reason. With them, the page opened in all 305 quiet
  starts that were tried, 280 on these Macs and 25 on one whose screen really is that small. And the last
  layout arrives last, because calls reach the native side in the order the page made them. This was tried
  on macOS 15.8 and 26.7.
- **Alternatives.** Asking again after a refusal was tried first. The page still stayed away in 12 of 105
  starts, because the new layout had come before the refusal, and nothing asked after that. Sending one
  report at a time was tried as well. It guarded against reports that overtake each other on their way,
  which does not happen.
- **Trade-offs.** None known.
- **Risks.** None known.
- **Migration.** None. The distances are never stored.

### 16. The provider's page stays in the window when it closes (necessary)

- **Problem.** Closing the window hides the app, and the interface hid the provider's page as well. It
  showed the page again when the native side said that the window was open. But macOS sends the message for
  that only after a click in the Dock or in the Finder [32]. After ⌘Tab, the room for the page stayed empty.
  *Reproduced* with a simulated ⌘Tab on macOS 15.8, and on 26.7 by bringing Prompter to the front without
  the Dock.
- **Choice.** The page stays as it is. The native side only says that the window has been shown, because
  after a quiet start at login the interface waits for that. This never has to be taken back, so no message
  about it can be missed or come too late.
- **Why.** WebKit treats a page as hidden when its window is, whether or not its view is hidden too [27].
  The page is back together with the window, however the user returns.
- **Alternatives.** Showing the page when the window gets the keyboard, or when macOS says that a hidden app
  can be seen again. Either would bring the page back a moment after the window, and keep a state that can
  be wrong.
- **Trade-offs.** Closing the window no longer ends a placement. Afterwards the prompt is in the provider's
  text box, or a message says why not. And a page that could not open is no longer asked for when the window
  is opened again, only after a new layout, a dialog or a switch of the provider, or with the next prompt.
- **Risks.** WebKit has to rest a page whose window is hidden. For the page's text cursor, that took one more
  change (decision 17). CI reports at every push what Prompter needs with its window closed. The fault of
  decision 17 does not show there, because CI's Mac has only three cores [25, 33], but a test finds it.
- **Migration.** None.

### 17. While the app is hidden, its window is off the screen too (necessary)

- **Problem.** After the window was closed, a text cursor could go on blinking in it where nobody saw it. That
  cost about 5 % of one core for about eight minutes, until WebKit put the page to sleep. Closing the window
  hides the app, and a page in a hidden app does not have the keyboard. But WebKit looks for that at a bad
  moment [33]. When macOS has just hidden the app, AppKit names the hidden window as the key window, the one
  that gets the keys, until the app is inactive some hundredths of a second later. Nothing tells WebKit about
  the end of that. *Reproduced:* in all of 48 closings on macOS 15.8 and 26.7, AppKit named the hidden window,
  and in 22 of them the page went on. This was so before. But until decision 16, closing the window hid the
  provider's page too, and took the keyboard from it.
- **Choice.** Once macOS has hidden the app and its window, Prompter takes the window off the screen itself.
  When macOS shows the app again, Prompter puts the window back.
- **Why.** AppKit does not name a window that is off the screen, so WebKit gets the right answer whenever it
  asks. macOS announces both moments, for every way to close and to return. On GitHub's Intel and Apple-silicon
  Macs, a page of Prompter went on in 123 of 344 closings before and in none of 612 now, and Prompter needs
  about 0.5 % of one core with its window closed. On Apple silicon, WebKit was told to draw in a process of
  its own, as for decision 13. In 576 returns with ⌘Tab, the Dock, a second start, a click or a command to
  the app, the keyboard and the text cursor were where they had been. In the other 36, the trial had not made
  Prompter the active app, and the version before did the same. The window comes back all at once and to its
  place among the others. If it comes later than before, that could not be told from the spread.
- **Alternatives.** They were tried in the same way. Putting the window back at once makes macOS show the whole
  app again. Making the app inactive first does not help. Taking the keyboard from the page does, but a rich
  editor then forgets where its text cursor was. Sending WebKit the message of AppKit that it misses helps as
  well, but that message is AppKit's to send.
- **Trade-offs.** Other programs do not see the window while the app is hidden, and before they did.
- **Risks.** The window depends on a message of macOS to come back. It came each time: when a display was
  unplugged meanwhile, on another desktop, with Stage Manager, with an open question, and, tried on macOS 15
  only, behind an app in full screen and with an open file dialog. macOS before 15 was not tried. Prompter
  leaves two kinds of windows to macOS, because taking them did harm in the trials:
  - *On its way into full screen.* If the app is hidden just then, the window stays on the screen, and macOS
    makes the app active again. When Prompter took such a window, its page had no keyboard after that. Since
    decision 18, closing the window no longer hides the app at that moment, but ⌘H still can.
  - *On its way into the Dock.* On GitHub's Intel Macs with macOS 26, minimising often does not end, and AppKit
    stands still for six seconds when the window is opened from the Dock then. When Prompter took such a
    window, this happened at every return. A page in it can go on as before.

  A test hides a real app. It looks for a key window at the last moment before the app is inactive, and
  whether a window that stays on the screen is left there. No test looks at the way into the Dock, because
  the window is there too soon on the Mac that runs the tests.
- **Migration.** None.

### 18. In full screen, closing the window leaves full screen first, and ⌘H is off (necessary)

- **Problem.** ⌘W and the red button hide the app, and so does ⌘H. In full screen, that went wrong. If the next
  app had no window, as the Finder often has none, Prompter's window stayed on the screen, and only the
  keyboard went to that app. If the next app had one, Prompter was hidden, but it came back in full screen.
  *Reproduced* on macOS 15.8 and 26.7. Prompter also saved the size of the whole screen as the size of its
  window. macOS 26 adds a fault of its own: sometimes it does not finish the way out of full screen. Then
  Prompter's window is gone, but AppKit takes it for visible. So AppKit does not put it back when the app is
  shown again, and Prompter is in front of an empty desktop. *Reproduced* in 4 of 53 starts of the packaged app
  on GitHub's Macs with macOS 26.7, and never with macOS 15.8.
- **Choice.** If the window is closed in full screen, Prompter lets it leave full screen, and hides the app when
  macOS says that the window is back. If Prompter is opened again before that, the window stays. The frame of a
  window in full screen is not saved, so the last normal one is kept. ⌘H does nothing in full screen: AppKit
  checks again which commands of the app's menu can work, and it turns this one off there. To find a window that
  macOS has lost, decision 17 no longer asks AppKit whether the window is visible, but whether macOS can hide
  it [38]. If it can, the window is off the screen while the app is hidden, and Prompter puts it back. The
  window begins to leave full screen only when tao, Tauri's window library, is through with ⌘W. When Prompter
  sets up its window, it tells AppKit that the window can go into full screen [40].
- **Why.** After the message of macOS, the window is an ordinary one again. Hiding it, decision 17 and the way
  back work as always, and AppKit has restored the normal frame itself. For ⌘H, macOS has a rule: in TextEdit and
  Safari, the command is off in full screen. It was on in Prompter only because Tauri's menu library tells
  AppKit not to check [37]. A window cannot be hidden in full screen or on its way there, where decision 17 has
  to leave it alone. A window that macOS has lost can be. In 257 starts with this change, macOS lost the window 4
  times, and it came back each time. If tao is not through, the app can stop for good. Before the animation,
  AppKit draws the window if something in it has changed, and tao takes a lock to draw that it already holds
  while it tells the app of ⌘W [39]. *Reproduced* on macOS 15.8 and 26.7: 6 of 6 tries each with something to
  draw, and none any more with this choice. If the window does not say that it can go into full screen, as
  Tauri's never does, AppKit works it out each time it draws the title bar, and says no while it takes the app
  for one that has no windows. If the answer changes in the middle of the drawing, AppKit adds a button to the
  views it is going through, and the app crashes. *Reproduced* on macOS 15.8 with the test for full screen, 8
  times in about 6,300 closings. For a moment after macOS has hidden this test, the answer is no: it changed
  about 700 times in 2,200 closings, on macOS 26.7 too, and never in 3,900 once the window had said that it can.
  The test is a program without an app bundle. Put into one, the answer did not change in 357 closings, so the
  packaged app was probably never in danger. But its window is one for full screen, and with this it no longer
  depends on what AppKit makes of the state of the app.
- **Alternatives.** Hiding the app as soon as the window begins to leave: macOS 26 can lose the window then. A
  fixed delay: the way into full screen or back took about 0.7 seconds in most tries and 2.2 in one, so any
  delay is a guess. Tauri's `set_fullscreen(false)`: Tauri takes the window for a normal one from then on,
  although it is still on its way, and a second ⌘W hides the app too soon. Hiding the app only when the window
  can be seen again: tried. A window that macOS has lost is never seen, so ⌘W did nothing any more. ⌘H that
  leaves full screen like ⌘W: no other app does that, and it would need a command of our own in place of the
  one of macOS. A newer tao no longer stops there, but it needs Tauri 2.12 and Rust 1.90 (decision 11).
- **Trade-offs.** In full screen, the app is hidden about 0.7 seconds after ⌘W, when macOS has moved the window.
  ⌘H no longer hides Prompter in full screen, which had worked if the next app had a window. If the window was
  moved, then put into full screen, and Prompter was quit there, it opens where it was before the move.
- **Risks.** Prompter depends on the message of macOS to hide the app. After full screen, tao gives the
  keyboard to the view behind the pages [36], where typing does nothing. Prompter gives it back to the page
  that had it, but a rich editor may have forgotten where its text cursor was. While the window is on its way
  into full screen or back, for less than a second, AppKit still allows ⌘H. The window and the keyboard came
  back in 96 tries at such moments on each of the two versions of macOS. If macOS loses the window and nobody
  closes it, for example after a click on the green button, Prompter does not notice. If Prompter puts a lost
  window back, the transparent window with which AppKit covers the screen during the animation comes back too.
  In a trial with a similar window, it was behind Prompter's, and clicks reached Prompter. This
  was not tried with AppKit's own. Nobody has looked at what can be seen beside the window on a larger screen.
  On GitHub's Intel Macs with macOS 26, the way into full screen often does not end, so nothing of this was
  tried there. In the test program, macOS did not hide the app while one ⌘W followed the other without a pause,
  so it may wait until someone who holds the keys down lets go.
- **Migration.** None.

### Considered and left alone

- **Context or a reducer instead of Zustand.** The stores are used outside React as well, by the
  placement machine and native events. Context cannot do that.
- **Events instead of commands, or the reverse.** Commands ask and answer, events announce. The code
  already follows that.
- **`NSPasteboard` notifications instead of polling.** AppKit offers none for changes by other apps.
- **Reading the clipboard's text in Rust plugins.** The plugins save one text value. Prompter restores
  every format of every item.
- **Closing a provider page that is hidden for long.** It would free 200 to 380 MB, and lose unsent text,
  temporary chats and answers that are still being written. When memory gets short, macOS compresses such
  a page by itself: in a test it kept 183 of 200 MB that way, and ended none.
- **One WebKit process pool for all pages.** Each page brings its own, which lists the fonts of the system
  once more. Tried on three Macs in 96 pairs of starts, sharing one saved neither time nor processor time
  that could be told from the spread. Apple's interface for it is deprecated [24].
- **Preact instead of React.** It would make the app 0.1 MB smaller, and it lacks `useEffectEvent`, which
  the dialogs use.
- **`panic = "abort"`.** It belongs to Tauri's advice for a small app [22], but one crashed thread would
  then end Prompter.
- **No number formats at the start.** The first one costs WebKit about 30 ms on GitHub's Macs. In 30 pairs
  of starts without it, a gain of that size could not be told from the spread.
- **Opening both providers at the start.** The second page would be there at once, but it takes 200 to 380
  MB, also for those who never use it.
- **The interface only when the window is opened.** After a quiet start at login, Prompter waits with 68 MB
  on GitHub's Intel Macs, 49 of them in WebKit's processes. These would not be there, but the first opening
  and the first Quick Capture would have to wait until the interface has started.
- **No codes from Mail and Messages in text fields.** macOS 26 offers them in every app, and starts a helper
  for it that takes 7 to 11 MB, and 0.2 to 0.5 seconds of processor time at a start. An app can restrict
  them to fields that ask for a code [28]. WebKit does not say which fields of a page do, so the codes would
  disappear where they help: in the sign-in pages.
- **Cheaper typing.** On GitHub's Intel Macs, a key press in a text of 2,000 characters takes 32 to 35 ms of
  processor time, and Prompter's own code 2 to 3 of them. The rest is WebKit's and AppKit's, and half of it
  is drawing. In a text of 200,000 characters it takes 85 to 107 ms, about 40 % of them in Prompter's code.
  A layer of its own for the text box or for the counter made no difference that could be told from the
  spread. Nor did hiding everything else in the window, or measuring a prompt only when it is near the size
  limit.
- **A quicker first ⌘H.** On GitHub's Intel Macs with macOS 15, the first one after a start takes three
  seconds, in TextEdit as well. macOS fills the Services menu for it and asks the Shortcuts service, which
  does not answer there. Without that menu it would be quick, but people expect it in every Mac app.
- **A text cursor that does not blink.** While nobody touches Prompter, WebKit's blinking cursor is all that
  takes processor time in it: 4 to 12 % of one core on GitHub's Macs, and 2 to 3 more in the window server.
  WebKit draws every step of its fading again [29]. With a steady cursor, it is 0.1 to 0.2 % with ChatGPT and
  0.7 with Gemini, about as much as without any cursor. But that is one switch of macOS for all apps, "Prefer
  non-blinking cursor", and an app can only read it [34]. WebKit follows it [35], and offers apps nothing of
  their own: it does not know `caret-animation`, the CSS for this. If Prompter turned the switch, the cursor
  would change in every other app too. So the README names it, and Settings has a button that opens its page.
  An app that is open already follows at once on macOS 15, but on macOS 26 only after it has been started
  again.
- **Cheaper drawing of a blinking cursor.** A layer of its own for the text box, or for the box around it, made
  no difference at rest that could be told from the spread, on an Intel Mac.
- **Dialogs without the blur behind them, and a status dot that does not pulse.** Neither would save anything
  that could be told from the spread. With the cursor in a dialog, Prompter needed 5.0 % of one core with the
  blur and 5.9 without, the medians of six measurements each on an Intel Mac. With and without the pulsing dot,
  it was 0.2 % at most.
- **No drawing beneath the provider's page.** On a Retina screen, each picture of the interface takes 19 MB
  in a window of the default size, and 62 % of it lies beneath the pane. But WebKit never leaves the page's
  own layer without a picture [30], and a web view cannot leave out its middle.
- **Closing the provider's page together with the window.** It would free its memory, but an unsent text or
  a running answer would be lost. WebKit does part of it by itself. On GitHub's Intel Macs, all of
  Prompter's processes together take 0.4 to 0.9 % of one core with the window closed. After eight minutes the
  pages are put to sleep. Then it is 0.1 % at most, and ChatGPT's page went from 165 to 106 MB on one of them
  and from 135 to 101 on the other. In four returns after ten minutes, the page was there within 0.3 seconds
  after macOS had shown the app, with its text and its text cursor.
- **The provider's page in one process from the start.** WebKit begins it in one process and goes on in
  another, as it does whenever a page asks to be kept apart from others [31]. The first one is thrown away
  after about 0.5 seconds of processor time on Apple silicon and 0.1 on Intel. Only WebKit's private
  interface could prepare the second one ahead.

## Sources

1. Tauri 2, [Calling Rust](https://v2.tauri.app/develop/calling-rust/): commands without `async` run on
   the main thread.
2. Rust 1.88 standard library,
   [`fs/unix.rs`](https://github.com/rust-lang/rust/blob/1.88.0/library/std/src/sys/fs/unix.rs):
   `sync_all` uses `F_FULLFSYNC` on Apple systems.
3. WebKit,
   [`process-entitlements.sh`](https://github.com/WebKit/WebKit/blob/main/Source/WebKit/Scripts/process-entitlements.sh):
   the web content process carries the JIT entitlement.
4. Tauri 2, [Content Security Policy](https://v2.tauri.app/security/csp/), and tauri 2.11.6,
   `src/manager/mod.rs` (`replace_csp_nonce`): a style nonce is only added when the page has a `<style>`.
5. Apple, entitlements
   [allow-jit](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.allow-jit),
   [allow-unsigned-executable-memory](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.allow-unsigned-executable-memory)
   and
   [automation.apple-events](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.automation.apple-events).
6. Tauri 2, [macOS Application Bundle](https://v2.tauri.app/distribute/macos-application-bundle/): only
   add the entitlements the app needs.
7. Tauri 2, [State Management](https://v2.tauri.app/develop/state-management/), which quotes Tokio's advice
   on ordinary and asynchronous mutexes.
8. Apple, [Human Interface Guidelines: Dark Mode](https://developer.apple.com/design/human-interface-guidelines/dark-mode):
   avoid an app-specific appearance setting. For the native path: tao 0.35.3 `set_ns_theme` sets
   `NSApplication.appearance`, and WebKit's `WebViewImpl::effectiveAppearanceIsDark` reads the view's
   effective appearance.
9. MDN, [`<button>`: clicking and focus](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/button#clicking_and_focus):
   Safari does not focus a clicked button, by design.
10. WebKit,
    [`HTMLFormControlElement.cpp`](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/html/HTMLFormControlElement.cpp),
    `isMouseFocusable`.
11. MDN, [`keydown`](https://developer.mozilla.org/en-US/docs/Web/API/Element/keydown_event): ignore events
    that belong to text composition.
12. VS Code,
    [`textAreaEditContext.ts`](https://github.com/microsoft/vscode/blob/main/src/vs/editor/browser/controller/editContext/textArea/textAreaEditContext.ts):
    on macOS, only selections under 500 characters are written to the field that Accessibility reads.
13. Chromium,
    [`browser_accessibility_cocoa.mm`](https://github.com/chromium/chromium/blob/main/ui/accessibility/platform/browser_accessibility_cocoa.mm)
    (`AXSelectedText`): empty for a caret without a selection.
14. MDN,
    [browser compatibility data for `BigInt`](https://github.com/mdn/browser-compat-data/blob/main/javascript/builtins/BigInt.json):
    Safari 14.
15. Tauri 2, [Webview Versions](https://v2.tauri.app/reference/webview-versions/#webkit-versions-in-safari):
    the WebKit in each version of macOS. An app gets the one that came with the system.
16. OpenAI Developer Community,
    [ChatGPT is not working with Safari 15.6.1](https://community.openai.com/t/chatgpt-is-not-working-with-safari-version-15-6-1-15613-3-9-1-16-15613-june-15-2024/821878):
    a report by users, not a statement by OpenAI. OpenAI names no minimum version that could be found.
17. Vite, [`template-react-ts`](https://github.com/vitejs/vite/tree/main/packages/create-vite/template-react-ts):
    a root `tsconfig.json` that only refers to one file for each environment, and `tsc -b`.
18. WebKit,
    [`UnifiedWebPreferences.yaml`](https://github.com/WebKit/WebKit/blob/main/Source/WTF/Scripts/Preferences/UnifiedWebPreferences.yaml):
    `JavaScriptCanOpenWindowsAutomatically` is on by default on macOS. The independent review found it.
19. Apple, `CGEvent.h` and `CGEventSource.h`, which every macOS SDK contains
    ([copy](https://github.com/phracker/MacOSX-SDKs/tree/master/MacOSX11.3.sdk/System/Library/Frameworks/CoreGraphics.framework/Versions/A/Headers)):
    a simulated key press includes its modifiers, and a program posts it from the login session, not as a
    hardware driver.
20. GitHub,
    [`configure-tccdb-macos.sh`](https://github.com/actions/runner-images/blob/main/images/macos/scripts/build/configure-tccdb-macos.sh):
    on its machines, the program that runs the jobs has the Accessibility permission.
21. Rust, [Announcing Rust 1.84.0](https://blog.rust-lang.org/2025/01/09/Rust-1.84.0/): with
    `resolver = "3"`, Cargo prefers versions that fit the `rust-version` of the project.
22. Tauri 2, [App Size](https://v2.tauri.app/concept/size/): the settings of the release profile and
    `removeUnusedCommands`.
23. WebKit 7624.5.1.11.3, the version in macOS 26.7,
    [`GradientImage.cpp`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebCore/platform/graphics/GradientImage.cpp)
    (`drawPattern`): a repeated gradient goes through a picture of its full size.
24. WebKit 7624.5.1.11.3,
    [`WKProcessPool.h`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/UIProcess/API/Cocoa/WKProcessPool.h):
    deprecated since macOS 12.
25. WebKit 7624.5.1.11.3,
    [`WebPreferencesDefaultValues.cpp`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/Shared/WebPreferencesDefaultValues.cpp)
    (`defaultUseGPUProcessForDOMRenderingEnabled`) and
    [`PlatformEnableCocoa.h`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WTF/wtf/PlatformEnableCocoa.h):
    WebKit draws in a process of its own from macOS 14 on, if the Mac has four cores or more.
26. WebKit 7624.5.1.11.3,
    [`WebPageProxyCocoa.mm`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/UIProcess/Cocoa/WebPageProxyCocoa.mm)
    (`shouldForceForegroundPriorityForClientNavigation`).
27. WebKit 7624.5.1.11.3,
    [`PageClientImplMac.mm`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/UIProcess/mac/PageClientImplMac.mm)
    (`isViewVisible`): a page counts as visible if its view is not hidden and its window is shown and not
    covered.
28. Apple,
    [`NSAutoFillRequiresTextContentTypeForOneTimeCodeOnMac`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsautofillrequirestextcontenttypeforonetimecodeonmac):
    from macOS 26 on, every app that takes text offers codes that Mail and Messages received.
29. WebKit 7624.5.1.11.3,
    [`OpacityCaretAnimator.cpp`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebCore/platform/OpacityCaretAnimator.cpp):
    the text cursor fades in steps, and each step draws again.
30. WebKit 7624.5.1.11.3,
    [`RenderLayerBacking.cpp`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebCore/rendering/RenderLayerBacking.cpp)
    (`isSimpleContainerCompositingLayer`): the page's own layer is never left without a picture.
31. WebKit 7624.5.1.11.3,
    [`CrossOriginOpenerPolicy.cpp`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebCore/loader/CrossOriginOpenerPolicy.cpp)
    and
    [`WebPageProxy.cpp`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/UIProcess/WebPageProxy.cpp)
    (`triggerBrowsingContextGroupSwitchForNavigation`): a page with a `Cross-Origin-Opener-Policy` header gets
    a new process.
32. Apple,
    [`applicationShouldHandleReopen(_:hasVisibleWindows:)`](https://developer.apple.com/documentation/appkit/nsapplicationdelegate/applicationshouldhandlereopen(_:hasvisiblewindows:)):
    macOS sends this when someone opens a running app again in the Finder or uses the Dock.
33. WebKit 7624.5.1.11.3,
    [`WebPageProxyCocoa.mm`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/UIProcess/Cocoa/WebPageProxyCocoa.mm)
    (`scheduleActivityStateUpdate`), `PageClientImplMac.mm` (`isViewWindowActive`) and
    [`RemoteLayerTreeDrawingArea.mm`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/WebProcess/WebPage/RemoteLayerTree/RemoteLayerTreeDrawingArea.mm):
    after a window has changed, WebKit waits for the end of the drawing in progress. Then it asks the window
    and AppKit which one is the key window. If it draws in a process of its own [25], it goes on drawing a
    page that nobody sees.
34. Apple,
    [`prefersNonBlinkingTextInsertionIndicator`](https://developer.apple.com/documentation/accessibility/accessibilitysettings/prefersnonblinkingtextinsertionindicator):
    apps can read the switch, from macOS 15 on, but not set it.
35. WebKit 7624.5.1.11.3,
    [`AccessibilityPreferences.mm`](https://github.com/WebKit/WebKit/blob/WebKit-7624.5.1.11.3/Source/WebKit/Shared/Cocoa/AccessibilityPreferences.mm)
    (`prefersNonBlinkingCursor`): the app's process asks macOS for the switch and tells its pages.
36. tao 0.35.3, `src/platform_impl/macos/window.rs` (`restore_state_from_fullscreen`) and `util/async.rs`
    (`set_style_mask`): after full screen, tao sets the style of the window again and makes its own view the
    first responder.
37. muda 0.19.3, `src/platform_impl/macos/mod.rs` (`create_ns_item_for_submenu`), and Apple,
    [`autoenablesItems`](https://developer.apple.com/documentation/appkit/nsmenu/autoenablesitems): without it,
    AppKit asks nobody whether a command can work.
38. Apple, [`canHide`](https://developer.apple.com/documentation/appkit/nswindow/canhide): whether a window can
    hide when its app is hidden. That it is false in full screen was seen on macOS 15.8 and 26.7.
39. tao 0.35.3, `src/platform_impl/macos/view.rs` (`draw_rect`) and `app_state.rs` (`handle_redraw`). From
    0.37.3 on, `handle_redraw` first looks whether the app is being told of something, and draws later then.
40. Apple,
    [`fullScreenPrimary`](https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct/fullscreenprimary):
    the window can go into full screen. How AppKit decides without it was read in its machine code on macOS
    15.8.3 (`_effectiveCollectionBehavior`, `_implicitlyAllowsFullScreenPrimary` and `_updateButtons`), and the
    changing answers were recorded on macOS 15.8 and 26.7.
