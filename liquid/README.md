# Liquid

[Supported targets](../PLATFORMS.md) · [Crate map](../docs/architecture.md#rust-workspace-crates) · [Client architecture](../docs/concept/liquid-client-architecture.md) · [Roadmap](../PLAN.md)

## Run

With [build prerequisites](../TESTING.md#development-toolchain), the Office viewer they install and the [pinned Flutter release](app/pubspec.yaml), run `flutter run -d macos` from `liquid/app`. Liquid reopens the last Workspace under `~/Library/Application Support/Liquid/` (initially `Workspace/`). Keys stay in the keychain. Development builds use ad hoc signing. Releases require Developer ID, hardening and notarization without the App Sandbox.

Agents require [Meta-Harness](../meta-harness/README.md) and a signed-in provider such as Claude Code or Codex. Set `META_HARNESS_HOME` to an absolute path to override `~/.meta-harness`. The start page works without the service and the sidebar explains connection failures. Quitting Liquid leaves the service and agents running.

### Linux

Hold Shift to scroll sideways with the mouse wheel. Clicking a moving list stops its glide so you can select text. Ctrl+wheel and pinch gestures stay available for zoom.

[Spelling](../docs/design/guidelines.md#patterns) uses Enchant 2. Install a system dictionary such as `hunspell-en-us` or `hunspell-de-de` for each language you write.

Install the [Linux packages and pinned viewers](../TESTING.md#development-toolchain) and run `flutter run -d linux`. [package_liquid_deb.py](../scripts/package_liquid_deb.py) makes a `.deb` from `flutter build linux --release`. After a change to [the logo](../docs/design/liquid-logo.svg), `node scripts/logo-icons.mjs` redraws the app icons for Linux and macOS. Built on Ubuntu 22.04 it installs there and on newer systems: `sudo apt install ./liquid.deb`, and `sudo apt remove liquid` leaves your data and the link `~/.local/share/liquid/bin/liq`, which then leads nowhere. [Meta-Harness](../meta-harness/README.md#install) is installed apart.

Workspaces, `Threads/` and `liq` live in `~/.local/share/liquid`, settings in `~/.config/liquid`, the keys in the keyring. The socket of `liq` lives in `$XDG_RUNTIME_DIR/liquid` (by default `/run/user/<uid>`) if that folder belongs to the same account and no other may write to it, otherwise beside them. Dates, the first day of the week and numbers follow the system's formats (`LC_ALL`, then `LC_TIME` or `LC_NUMERIC`, then `LANG`), not the language of the interface. Ctrl replaces ⌘, Ctrl+Shift does so in a terminal, where plain Ctrl belongs to the shell. Alt+← and Alt+→ go back and forward too, unless a text field, a terminal or a control that moves by arrows, such as a Table, takes them; Ctrl+Q quits, F11 toggles full screen, also from a terminal, and Ctrl+Y redoes. [Web embeds](../SECURITY.md#web-embeds) use the system’s WebKitGTK 4.1. The package registers [thread links](../SECURITY.md#liquid-workspace-access--external-agent-edits). Thread notifications use the desktop notification service. Sounds use the system bell. [HTML renders](../SECURITY.md#liquid-html-renders) and [sealed previews](../SECURITY.md#files-and-exports) need Wayland and WebKitGTK 2.52.6 or later outside Snap and Flatpak. PDFs up to 50 MB use a sealed preview. Printing a PDF, saving a copy with notes and ink to text remain unavailable.

Copy and paste take text, HTML, Table cells, link titles, PNG pictures and files, as on macOS. Wayland gives the clipboard only to the program with keyboard focus.

### Agent hosts and projects

Before use, isolate the account, files, installed programs, services and networks the agent can reach. Use separate environments for separate trust domains. [Full Access](../SECURITY.md#meta-harness-agent-sessions) lets agents run commands without asking. Only after isolation, change any restricted thread explicitly in T3 Code and reopen it in Liquid.

- In Settings → Agent hosts enter the address and code from [device pairing](../meta-harness/README.md#remote-access-and-host-links). Removing a host forgets its token and hides its threads locally. Revoke the exact name shown in the removal dialog on the remote host to end pairing there.
- The sidebar lists responding hosts' threads with remote machine icons. Offline hosts retry with backoff up to five minutes and immediately on foreground, waking, a changed network, selection or pairing. This Mac's own service is found within a second of its start. Rejected pairings require pairing again. See [host handling](app/lib/src/session/session_hosts.dart).
- Use for threads sets the New thread picker's host. The folder must exist there. `LIQUID_PROJECT` offers a directory first. Starting from a project row uses its listing host. The first message starts the thread.
- Choosing **No project** starts a thread on This Mac in a fresh timestamped `Threads/` folder under Liquid's support directory (`~/Library/Application Support/Liquid` on macOS, [Linux](#linux)).
- At a turn boundary use ··· to move a Claude Code or Codex session through its project's Git remote between responding hosts. The target shows the transcript above a handoff marker. The source becomes read-only. See [moves and risks](../SECURITY.md#meta-harness-agent-sessions).

## Dart syntax

Write primary constructors with declaring parameters, and dot shorthands for values and named constructors where the context type is clear (`.center`). Unnamed constructors, static methods and `dart:async` types keep their name. The [lints](app/analysis_options.yaml) reject the older constructor form. No lint exists for shorthands.

## Bridge changes

After editing [the API](liquid-bridge/src/api), run `flutter_rust_bridge_codegen generate` from `liquid/app`, then `cargo fmt --all`. Install via `cargo install --locked flutter_rust_bridge_codegen@<version>` matching flutter_rust_bridge in [pubspec](app/pubspec.yaml). Commit generated bindings without web support. Update the prebuilt version and SHA-256 in [CI](../.github/workflows/ci.yml) together so regeneration matches.
