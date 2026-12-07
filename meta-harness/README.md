# Meta-Harness

M2 in progress; product and runtime shape: [Meta-Harness V-Spec](../docs/concept/V-Spec_MetaHarness.html), native targets and availability: [PLATFORMS.md](../PLATFORMS.md).

## Layout

- `meta-harness-core/`, `meta-harness-cli/` — the crates and their responsibilities: [architecture](../docs/architecture.md#rust-workspace-crates).
- `install.sh` — the bundle's installer on macOS and Linux; on Windows `meta install` does its work.
- `t3.lock` — the pinned T3 release and each archive's SHA-256; `scripts/install-t3.mjs` installs it.

## Install

No release is published yet. A release's `meta-harness-<version>-<platform>.tar.gz` (`darwin-arm64` or `linux-x64`) and `SHA256SUMS` are downloaded in a browser from the [GitHub Releases page](https://github.com/Open-Equilibrium/watershed/releases) and checked before anything is unpacked, as for [Flow Agent](../README.md#download-installation-on-linux-or-macos):

Set `version` to the release's version and `platform` to `darwin-arm64` or `linux-x64` first:

```sh
grep " meta-harness-$version-$platform.tar.gz\$" SHA256SUMS | shasum -a 256 -c -
tar -xzf "meta-harness-$version-$platform.tar.gz"
sh "meta-harness-$version-$platform/install.sh"
```

On Windows 11 x86_64, the download is `meta-harness-<version>-win32-x64.zip`. After `Get-FileHash` matches its line in `SHA256SUMS`, unpack it and run `bin\meta.exe install` from the unpacked folder: it copies `meta.exe` and T3 Code into `%LOCALAPPDATA%\Programs\Meta-Harness` (`--prefix` chooses another folder) and starts a logon task in the Task Scheduler that runs `meta serve` without a window or administrator rights (`--no-service` skips it).

On macOS and Linux, the installer puts `meta` and the pinned T3 Code into `~/.local/meta-harness` (`--prefix` chooses another folder) without administrator rights and starts the login service (`--no-service` skips it; `meta service install` starts it later). A newer archive installs the same way over the old one, with the same `--prefix`, and restarts the service; `meta uninstall` removes the service and the installation and keeps the data. The service logs to `service.log` in the data folder. On Linux the service keeps running after logout only with lingering ([PLATFORMS.md](../PLATFORMS.md)); on Linux, `sha256sum -c` replaces `shasum -a 256 -c`. `scripts/package-meta-harness.mjs` packs a bundle from a built `meta` and the folder `scripts/install-t3.mjs` unpacks. Build that `meta` on its own, `cargo build --release --locked -p meta-harness-cli`: a build together with Liquid's crates merges their SQLCipher, and outside macOS its OpenSSL, into it (ADR-0319).

## Run from the repository

```sh
t3="$(node scripts/install-t3.mjs "$PWD/target/t3")"
META_HARNESS_T3="$t3" cargo run -p meta-harness-cli -- serve
cargo run -p meta-harness-cli -- status
```

`meta help` lists every command. Without `META_HARNESS_T3`, `meta serve` runs the T3 release installed beside it. The data folder is `META_HARNESS_HOME`, else `~/.meta-harness`.

## Remote access and host links

- `meta remote on [--port N]` listens on this computer's Tailscale addresses, on port 3774 by default, across restarts; `meta remote off` stops it and ends its connections; `meta remote status` shows it. If the port is busy when the service starts, `meta remote status` says it is not listening yet and the port is tried again every 30 seconds; `meta remote on --port N` with a busy port fails at once and changes nothing. Turn it on before `meta invite --host`.
- `meta invite --device` or `meta invite --host [--access LEVEL]` prints a pairing code, valid for five minutes and one use, with the addresses to pair with. A host's `LEVEL` is the highest level its agents get here, `auto` by default.
- `meta host agents on|off` accepts agents from other hosts here; it is off until turned on.
- `meta host add ADDRESS CODE [--access LEVEL]` links the host at ADDRESS; `LEVEL` is `read-only`, `approval-required`, `auto-accept-edits`, `auto` or `full-access`, and defaults to the level the other host invited. The other host refuses a higher one.
- `meta host list`, `meta host remove NAME` (unlinks a host and its peer link; the other host keeps the pairing until `meta host revoke` there) and `meta host revoke NAME` (refuses a paired client's token from its next connection on and ends the T3 pairing codes and sessions that link made; the T3 peer link stays until `meta host remove`) manage them. A host pairs under its name and four hex digits, as `meta host list` and the error that names it show, and `revoke` takes that exact name.

A link needs `meta host agents on` on both hosts and `meta remote on` on the host to link to, then the code from `meta invite --host` there, given to `meta host add` on the other. Threads move over the T3 peer link, which T3 publishes over Tailscale Serve HTTPS (ADR-0350); a host without Tailscale serves T3 on loopback only and cannot be linked to. A T3 peer link expires after 30 days idle, and then `meta host add` links it again. Before this release the host links were stored differently and have no migration: link every host again with `meta host add`. Both hosts run the same Meta-Harness API (version 3), so update them together. Trust limits: [SECURITY.md](../SECURITY.md#meta-harness-service-and-configuration); mechanism: [V-Spec](../docs/concept/V-Spec_MetaHarness.html#orchestration).

Contract tests run against the pinned release with a scripted ACP agent, through the service: `META_HARNESS_T3=<pinned t3> cargo nextest run --config 'target."cfg(all())".runner = ["node", "<repository>/scripts/run-isolated-rust-test.mjs"]' -p meta-harness-core --test t3_contract`, through the isolation runner as every Rust test (TESTING.md).
