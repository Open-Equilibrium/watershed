# Liquid

[Supported targets](../PLATFORMS.md) · [Crate map](../docs/architecture.md#rust-workspace-crates) · [Client architecture](../docs/concept/liquid-client-architecture.md) · [Roadmap](../PLAN.md)

## Run

With [build prerequisites](../TESTING.md#development-toolchain), the Office viewer they install and the [pinned Flutter release](app/pubspec.yaml), run `flutter run -d macos` from `liquid/app`. Liquid reopens the last Workspace under `~/Library/Application Support/Liquid/` (initially `Workspace/`). Keys stay in the keychain. Development builds use ad hoc signing. Releases require Developer ID, hardening and notarization without the App Sandbox.

Agents require [Meta-Harness](../meta-harness/README.md) and a signed-in provider such as Claude Code or Codex. Set `META_HARNESS_HOME` to an absolute path to override `~/.meta-harness`. The start page works without the service and the sidebar explains connection failures. Quitting Liquid leaves the service and agents running.

### Agent hosts and projects

- In Settings → Agent hosts enter the address and code from [device pairing](../meta-harness/README.md#remote-access-and-host-links). Removing a host forgets its token and hides its threads locally. Revoke the exact name shown in the removal dialog on the remote host to end pairing there.
- The sidebar lists responding hosts' threads with remote machine icons. Offline hosts retry with backoff up to five minutes and immediately on foreground, waking, a changed network, selection or pairing. This Mac's own service is found within a second of its start. Rejected pairings require pairing again. See [host handling](app/lib/src/session/session_hosts.dart).
- Use for threads sets the New thread picker's host. The folder must exist there. `LIQUID_PROJECT` offers a directory first. Starting from a project row uses its listing host. The first message starts the thread.
- Choosing **No project** starts a thread on This Mac in a fresh timestamped `Threads/` folder under Liquid's support directory. See Environment for its path. Permissions default to Supervised unless changed in Settings → Chat → New threads.
- At a turn boundary use ··· to move a Claude Code or Codex session through its project's Git remote between responding hosts. The target shows the transcript above a handoff marker. The source becomes read-only. See [moves and risks](../SECURITY.md#meta-harness-agent-sessions).

## Liquid key

Opt into Caps Lock on first launch or in Settings → Shortcuts. On macOS 13+ the [login helper](app/macos/LiquidKey/main.swift) maps it to F18 system-wide on all keyboards. Tap to open Liquid, Shift+Caps Lock to toggle Caps Lock. Without extra permissions a chord within 50 ms may count as a tap.

Standard profile, helper exit or account switch restores Caps Lock. On failure Liquid reports why and retains the profile. Fast user switching can briefly undo the incoming mapping, retried after 1 and 5 seconds. Disabling the login item stops the key. Liquid reports that on launch and continues without it. Restart Liquid or re-enable the key to relaunch a stopped helper.

For shortcut diagnostics `LIQUID_KEY_LOG=1` logs [filtered key events](app/lib/src/shortcuts/key_log.dart) to stderr at native and Flutter delivery for the Liquid key or ⌘/⌃ without ⌥. Run [helper checks](app/macos/LiquidKey/test.sh) to compile and test it.

## Dart syntax

Write primary constructors with declaring parameters, and dot shorthands for values and named constructors where the context type is clear (`.center`). Unnamed constructors, static methods and `dart:async` types keep their name. The [lints](app/analysis_options.yaml) reject the older constructor form. No lint exists for shorthands.

## Bridge changes

After editing [the API](liquid-bridge/src/api), run `flutter_rust_bridge_codegen generate` from `liquid/app`, then `cargo fmt --all`. Install via `cargo install --locked flutter_rust_bridge_codegen@<version>` matching flutter_rust_bridge in [pubspec](app/pubspec.yaml). Commit generated bindings without web support. Update the prebuilt version and SHA-256 in [CI](../.github/workflows/ci.yml) together so regeneration matches.
