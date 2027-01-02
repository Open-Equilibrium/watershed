# Meta-Harness

[Targets](../PLATFORMS.md) · [Crates](../docs/architecture.md#rust-workspace-crates) · [Service and CLI](../docs/concept/V-Spec_MetaHarness.html#surfaces)

## Install

No release yet. Download the platform archive and `SHA256SUMS` from [GitHub Releases](https://github.com/Open-Equilibrium/watershed/releases) in a browser. [Verify before extraction](../SECURITY.md#download-trust). Set `version` and `platform` (`darwin-arm64` or `linux-x64`). On Linux substitute `sha256sum -c` for `shasum -a 256 -c`.

```sh
bundle="meta-harness-$version-$platform"
awk -v file="$bundle.tar.gz" '$2 == file && NF == 2' SHA256SUMS | shasum -a 256 -c - &&
  tar -xzf "$bundle.tar.gz" &&
  sh "$bundle/install.sh"
```

On Windows 11 x86_64 compare `Get-FileHash` for `meta-harness-<version>-win32-x64.zip` with its entry before unpacking. Run `bin\meta.exe install` from the extracted folder.

Installation adds `meta`, `liq`, [pinned T3](t3.lock) and a user login service without administrator rights. Default prefix is `~/.local/meta-harness` or `%LOCALAPPDATA%\Programs\Meta-Harness` on Windows. Use `--prefix` to override, `--no-service` to skip startup and `meta service install` to enable it later.

Reinstall at the same prefix to upgrade and restart with the same T3 pin. `versions/` keeps the previous version. Reinstall refuses a different or unknown pin because it skips the [database backup and trial](../SECURITY.md#configuration-and-installation). In that case keep the existing installation and use `meta update`. If the service manager rejects the restart, the previous version stays. A new prefix or `meta uninstall` leaves the data in `META_HARNESS_HOME` (default `~/.meta-harness`).

If a damaged macOS or Linux login service file blocks reinstall or removal, use the inspection command in the error. Keep the file unless you can verify the installation and its original data folder. Stop only that installation’s service. Once stopped or absent, move the file aside, export `META_HARNESS_HOME` with the original data folder and run the error’s `service install` command with its quoted absolute path to `bin/meta`.

Stop a foreground service before installing a login service for the same data folder.

On Linux the installer can finish before the service is ready. Check with `meta status`. Read the service log with `journalctl --user -u meta-harness.service` (requires persistent logging). If the service PATH lacks a folder, add it in your terminal and run `meta service install`. This also updates older units and leaves any old `service.log` in place. On macOS and Windows the service still writes there.

If the connection to T3 is lost for good, the login service and foreground `meta serve` disconnect clients and start T3 again after five seconds. Each further try waits longer, up to 80 seconds. After five tries without ten minutes of steady work in between, Meta-Harness exits with an error, and systemd or launchd starts it afresh. On Linux, systemd keeps retrying every five seconds. From systemd 254, the delay grows to five minutes in six steps. While T3 is away, `meta status` fails. Check interrupted work after reconnecting. T3 can start a continuation.

## Update

`meta update` installs the newest signed release, `meta update VERSION` a newer one by name. Running threads are interrupted and continue afterwards. A version that does not start goes back by itself with nothing lost. `meta update back` returns to the version and the databases from before the last update; what they got since is lost, while settings files, agents' memory and projects stay as they are. Agents cannot use these commands. No release exists yet, so today's builds only say that they have no release keys. [What is checked](../SECURITY.md#configuration-and-installation)

## Run from the repository

From the repository root run the following, then use `cargo run -p meta-harness-cli -- status` in another terminal. Without the override, `meta serve` uses its adjacent T3 installation. See `meta help` for commands.

```sh
t3="$(node scripts/install-t3.mjs "$PWD/target/t3")" &&
  META_HARNESS_T3="$t3" cargo run -p meta-harness-cli -- serve
```

Use [isolated tests](../TESTING.md#development-toolchain) with `-p meta-harness-core --test t3_contract` for the scripted ACP contract. Build release binaries separately with `cargo build --release --locked -p meta-harness-cli -p meta-harness-launcher -p liquid-cli` to avoid linking Liquid's SQLCipher and OpenSSL. [Packaging](../scripts/package-meta-harness.mjs) takes `meta`, the launcher, `liq` and the installed T3 folder.

## Without Liquid

`meta run` starts a thread in this folder's project and follows it. Its exit code is 0 when the thread is done, 1 when it failed or was stopped and 2 when it waits for an answer, as in T3's own CLI. `--json` prints one object with the thread, its reply and its open requests. `meta run`, `meta schedule add` and `meta schedule run` exit 3 if the reply is lost. Check the reported ID with `meta sessions show THREAD` or `meta schedule list` before retrying. `meta sessions send` and `answer` exit 3 when the thread does not show the message or answer: look with `meta sessions show THREAD` before you try again.

```sh
meta run "Fix the failing test" --model codex/gpt-6.1 --worktree main
meta sessions answer THREAD REQUEST accept   # printed after exit code 2
meta attach THREAD
```

Leave out `--model` to see which models this host offers. Permissions start at `approval-required`. [Agents cannot use these commands](../SECURITY.md#meta-harness-service-and-configuration), nor `meta config import`, `approve`, `reject` and `mcp`.

Run [`meta config import`](../docs/concept/V-Spec_MetaHarness.html#setup-import) in a terminal on the computer with your personal Claude Code or Codex files. Review the selected changes, then review the resulting proposal separately with `meta config pending`.

Set an MCP value on each host with `meta config mcp set-env SERVER KEY` or `meta config mcp set-header SERVER KEY`. Type one hidden line and press Enter, or pipe one value. The command removes one final line break. Empty input changes nothing and returns an error. Append `--clear` to remove the value.

## Remote access and host links

Update both hosts together for matching API versions. T3 publishes peer links over [Tailscale Serve](meta-harness-core/src/t3/server.rs) HTTPS. Without Tailscale, T3 serves only on loopback. If the service's environment sets `T3CODE_TAILSCALE_SERVE`, T3 follows it. With `false` or an empty value T3 does not publish itself, so other hosts and webhooks from other computers cannot reach it, while `meta remote on` still listens for Liquid. An address left after a crash stays until you remove it (`tailscale serve status`). T3 does not start on a value it cannot read. See [trust and revocation](../SECURITY.md#meta-harness-service-and-configuration).

If T3 cannot publish, check whether another app such as T3 Desktop holds Serve port 443 with `tailscale serve status`. On Linux the service user may lack permission. As that user, run `sudo tailscale set --operator=$USER` to grant it. Resolve any port conflict and restart Meta-Harness.

1. On the receiving host run `meta remote on [--port N]` (default 3774). One usable address is enough. If none binds, the command leaves the setting unchanged. Every 30 s the service checks for address changes and retries missing listeners. Check `meta remote status`. Use `meta remote off` to stop listening and disconnect clients.
2. Run `meta invite --device` for Liquid or `meta invite --host [--access LEVEL]` for a host. Each prints addresses and a single-use code valid for five minutes. Host invitations default to `auto` and require the receiving host to publish T3 over Tailscale. Device invitations and outgoing links do not require local publication.
3. On the linking host, `meta host add ADDRESS [--access LEVEL]` asks for the code, or reads it from standard input, and accepts the invited level or less (`read-only`, `approval-required`, `auto-accept-edits`, `auto`, `full-access`). Relink after 30 idle days.
4. Hosts pair under their name plus a hyphen and four hex digits. On the receiving host, use the exact pairing name from `meta host list` with `meta host revoke NAME`. This ends pairing and revokes sessions. The T3 peer link remains until `meta host remove NAME` runs on the linking host. Removal alone leaves the remote pairing intact.
