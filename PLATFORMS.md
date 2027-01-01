# Platforms and capabilities

Release 1 requires native execution and verification per product and capability. Nothing has shipped.

| Product | Native Release 1 targets | Current evidence and gaps |
|---|---|---|
| Meta-Harness CLI, service and local control | Linux x86_64, macOS ARM64, Windows 11 x86_64 | [Install and remote access](meta-harness/README.md) in development. The Linux login service installs, starts and comes back after a crash on Ubuntu 24.04. CI builds and tests against T3 on Windows Server 2025, so Windows 11 itself has no CI evidence. ZIP installation with its logon task awaits verification on a user's machine. |
| Liquid desktop | Linux x86_64, macOS ARM64, Windows 11 x86_64 and ARM64 | Agent surface and local Workspace on macOS. [A first Linux version](liquid/README.md#linux) starts on Ubuntu 22.04 and 24.04 under X11 and runs on a Pop!_OS 24.04 laptop under Wayland. Apps, `liq app render`, App fonts and database previews use the [confined worker](SECURITY.md#liquid-app-runtime) on macOS and Linux x86_64. |
| Liquid mobile | Android ARM64 | Pending. [Mobile and headless contracts](docs/concept/V-Spec_Liquid.html) require separate evidence. |

Linux needs a systemd user manager for Meta-Harness and administrator-enabled lingering after logout. Liquid needs a Secret Service provider such as GNOME Keyring or KWallet. Linux ARM64 and Meta-Harness on Windows ARM64 follow Release 1. No Intel Mac, earlier Windows or Liquid web client support.

Build one solution for every system by default. Use a system's own technology only where people gain from it: web pages (its vendor's security updates), key storage, the spelling checker, notifications, background services and installation. Then one shared interface holds everything except a thin connection per system (ADR-0471).

Develop on native Linux x86_64 or macOS ARM64. CI can supply the other OS. Compilation, shared-kernel containers, portable tests or results from other distributions or OS versions cannot establish runtime support.
