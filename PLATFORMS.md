# Platforms and capabilities

Support is a product-and-capability contract, not a workspace-wide compilation claim. Release 1 requires native execution and verification on the targets below; a target in this table is not evidence that its implementation is available today.

| Product / capability | Release 1 native targets | Current implementation |
|---|---|---|
| Meta-Harness CLI, service and host-local agent control | Linux x86_64; macOS ARM64; Windows 11 x86_64 (ADR-0291) | In development on macOS ARM64 and Linux x86_64: `meta`, its login service and installer, running a pinned T3 Code server that Liquid's agent surface reaches (ADR-0281, ADR-0296), with remote access over Tailscale (ADR-0299) and host links through T3 Code's own peer links over Tailscale Serve HTTPS (ADR-0350); not released. Tailscale Serve needs MagicDNS and HTTPS certificates on the tailnet, and without Tailscale T3 serves on loopback only. The Linux login service is not yet verified natively. On Windows 11 x86_64, `meta` builds and its tests run against T3 Code in CI, with a logon task as its login service; installing from the ZIP is not yet verified on a person's machine. |
| Liquid desktop client | Linux x86_64; macOS ARM64; Windows 11 x86_64 and ARM64 | In development on macOS ARM64: the agent surface for a project's T3 Code sessions, including its Browser tab (WebKit, so macOS only), and the local Workspace, not released. Linux and Windows are not implemented. |
| Liquid mobile client | Android ARM64 | Not implemented. |

On Linux, Meta-Harness's login service needs a systemd user manager and keeps running after logout only once an administrator enables lingering for the user. Linux ARM64 and Meta-Harness on Windows 11 ARM64 follow after Release 1; the Liquid client runs natively on Windows 11 ARM64 from Release 1. Earlier Windows versions and macOS x86_64 (Intel Macs) are unsupported by every product (ADR-0218). Liquid ships native apps only, with no web client (ADR-0228). On Linux, Liquid keeps its replica key in the Secret Service, so the desktop session needs a provider such as GNOME Keyring or KWallet. Liquid's mobile and headless capabilities retain their separate contracts in its [V-Spec](docs/concept/V-Spec_Liquid.html); desktop support does not certify them.

Other Linux distributions or OS versions do not acquire a support claim from sharing an architecture or passing compilation; each product establishes its own runtime evidence.

## Execution and development boundaries

Watershed development targets native Linux x86_64 and macOS ARM64. A Mac can run native development and macOS verification while Linux CI supplies Linux evidence; no local Linux computer is required. Cross-compilation, containers sharing a host kernel, and platform-independent tests do not replace native tests on both release targets.
