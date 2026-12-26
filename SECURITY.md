# Security policy

## Supported versions

Until Prompter has a stable public release channel, only the latest commit on the default branch is supported with security fixes.

## Reporting a vulnerability

Please use this repository's [private GitHub security advisory form](https://github.com/navasnoozy/prompter/security/advisories/new). Do not include credentials, private prompt content, clipboard data, or provider session material in a public issue.

Useful reports include the affected commit or version, macOS version and architecture, reproducible steps, impact, and a minimal proof of concept. Reports involving ChatGPT or Gemini should clearly distinguish Prompter behavior from behavior owned by the provider website.

## Security boundaries

- The local main WebView may invoke only explicitly allowlisted native commands.
- Provider WebViews receive no Tauri IPC capability, whatever page they show. A page can answer only through a `prompter://` address, and only an answer that names the provider and request ID of the placement in progress is accepted.
- Page loading inside a provider WebView is not restricted: a link or redirect can take the pane to any website. WebKit reports page and iframe loads through the same hook, and Tauri passes on only the URL, so blocking by host would also break the provider's own frames.
- Prompt placement requires the provider's exact HTTPS host and port. The native layer checks them before it runs the fill script, and the script checks them again in the page before it changes anything.
- A link that opens a new window stays in the pane only for exact provider and sign-in hosts over HTTPS. Other `http` and `https` links open in the default browser, and every other scheme is ignored. A page can open one only right after a click or a key press, or while Prompter places a prompt, which WebKit treats like a click.
- The main WebView loads only the scripts and styles that ship with the app, and connects to nothing but the native commands. Its content policy allows no inline code or style, no evaluated code, and no form submission to an address.
- The app is signed with the hardened runtime and asks for no exception from it.
- Settings commands use a fixed Application Support path and a fixed key schema.
- Quick Capture bounds and materializes the clipboard snapshot before Copy, then checks the focused Accessibility element, frontmost process, and pasteboard change count at guarded points. An observed mismatch aborts capture or skips restoration instead of overwriting another clipboard update.
- Prompt and clipboard contents must never be written to operational logs. After a panic, the log therefore keeps the place, and the message only if it is a fixed text from the source code.

Changes to any of these boundaries require focused regression tests and a manual macOS smoke test before release.

## Platform limits

The macOS pasteboard API does not provide Prompter with an atomic snapshot/copy/restore transaction. Another application can update the pasteboard between two successful checks, a delayed synthetic Copy can arrive after the timeout, and AppKit may materialize representation data before Prompter can enforce its byte limit. The implementation reduces these risks and refuses to overwrite an observed external update, but it does not claim mathematical clipboard isolation. Release testing must include simultaneous-copy, focus-change, timeout, rich-data, and quit-during-capture cases on supported macOS versions.

Capture outcomes are intentionally held only in a bounded in-memory queue (the newest eight) so selected text is not persisted to disk. A renderer/process crash or a larger undrained burst can therefore lose an outcome. During an active clipboard fallback, every ordinary quit (`Command + Q`, the Dock, the menu-bar item, or a logout) prioritizes completing the guarded transaction over availability; each Accessibility call waits at most three seconds for the other app, and the first one that stays unanswered ends the capture, but a lazy pasteboard provider that never answers can delay exit indefinitely.

Provider websites and their authentication policies are external security boundaries. The pane has no address bar and does not show which website is open, so a user who follows a link to an imitation sign-in page gets no warning from Prompter. Prompter will not place a prompt there, but it cannot stop the user from typing into that page. Every supported provider and login flow must still be smoke-tested on a clean profile before release.
