use std::num::IntErrorKind;

use meta_harness_core::{Access, ClientKind, DEFAULT_REMOTE_PORT, remote};

use crate::{USAGE, pairing, print};

const ACCESS_LEVELS: &str = "read-only, approval-required, auto-accept-edits, auto or full-access";
const CODE_ARGUMENT: &str = "meta host add takes no pairing code as an argument, because other \
     users of this computer can read it there. Run meta host add ADDRESS and enter the code at the \
     prompt, or pass it on standard input.";
const PORT_RANGE: &str = "The port must be 1-65535.";

pub async fn remote(host: &remote::Host, args: &[&str]) -> Result<(), String> {
    match args {
        ["on", rest @ ..] => {
            let status = host.remote_on(port(rest)?).await?;
            println!("Remote access is on at {}.", status.addresses.join(", "));
            Ok(())
        }
        ["off"] => {
            host.remote_off().await?;
            println!("Remote access is off.");
            Ok(())
        }
        ["status"] => {
            match host.remote_status().await? {
                Some(status) => match status.waiting {
                    Some(reason) => println!("Remote access is on, not listening yet: {reason}"),
                    None => println!("Remote access is on at {}.", status.addresses.join(", ")),
                },
                None => println!("Remote access is off."),
            }
            Ok(())
        }
        _ => Err(format!("unknown remote command\n{USAGE}")),
    }
}

fn invite_request(args: &[&str]) -> Result<(ClientKind, Access), String> {
    match args {
        ["--device"] => Ok((ClientKind::Device, Access::default())),
        ["--host", rest @ ..] => Ok((
            ClientKind::Host,
            access("meta invite", rest)?.unwrap_or_default(),
        )),
        ["--device", "--access", ..] => Err("--access goes only with --host.".to_owned()),
        ["--device", extra, ..] => Err(format!("meta invite does not take {extra} after --device")),
        _ => Err("meta invite needs --device or --host".to_owned()),
    }
}

pub async fn invite(host: &remote::Host, args: &[&str]) -> Result<(), String> {
    let (kind, access) = invite_request(args)?;
    let status = host
        .remote_status()
        .await?
        .ok_or("Remote access is off; turn it on first with meta remote on.")?;
    if let Some(reason) = status.waiting {
        return Err(format!("Remote access is on, not listening yet: {reason}"));
    }
    let code = host.invite(kind, access).await?;
    println!("Pairing code {code}, valid for 5 minutes and for one use.");
    for address in &status.addresses {
        println!("  address {address}");
    }
    Ok(())
}

pub async fn host(host: &remote::Host, args: &[&str]) -> Result<(), String> {
    match args {
        ["add", address, rest @ ..] => {
            let access = add_access(rest)?;
            let (name, access) = pairing::interruptible(async {
                let code = pairing::code().await?;
                host.host_add(address, &code, access).await
            })
            .await?;
            println!("Linked {name} at {} access.", access.as_str());
            Ok(())
        }
        ["list"] => print(&host.hosts().await?),
        ["remove", name] => {
            let client = host.host_remove(name).await?;
            println!(
                "Removed {name}. Its Meta-Harness pairing stays on {name} until \"meta host revoke {client}\" runs there."
            );
            Ok(())
        }
        ["revoke", name] => {
            host.revoke_client(name).await?;
            println!("Revoked {name}.");
            Ok(())
        }
        _ => Err(format!("unknown host command\n{USAGE}")),
    }
}

fn add_access(args: &[&str]) -> Result<Option<Access>, String> {
    match args {
        [] => Ok(None),
        ["--access"] => access("meta host add", args),
        ["--access", level] => Access::parse(level)
            .map(Some)
            .ok_or_else(|| format!("That is not an access level: {ACCESS_LEVELS}.")),
        _ => Err(CODE_ARGUMENT.to_owned()),
    }
}

pub(crate) fn port(args: &[&str]) -> Result<u16, String> {
    match args {
        [] => Ok(DEFAULT_REMOTE_PORT),
        ["--port", text] => match text.parse::<u16>() {
            Ok(0) => Err(PORT_RANGE.to_owned()),
            Ok(port) => Ok(port),
            Err(error) if matches!(error.kind(), IntErrorKind::PosOverflow) => {
                Err(PORT_RANGE.to_owned())
            }
            Err(_) => Err(format!("{text:?} is not a number.")),
        },
        _ => Err("meta remote on takes --port N".to_owned()),
    }
}

pub(crate) fn access(command: &str, args: &[&str]) -> Result<Option<Access>, String> {
    match args {
        [] => Ok(None),
        ["--access", text] => Access::parse(text)
            .map(Some)
            .ok_or_else(|| format!("{text:?} is not an access level: {ACCESS_LEVELS}.")),
        _ => Err(format!("{command} takes --access LEVEL")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flags_take_their_defaults_and_refuse_what_they_do_not_name() {
        assert_eq!(port(&[]), Ok(DEFAULT_REMOTE_PORT));
        assert_eq!(port(&["--port", "4000"]), Ok(4000));
        assert!(
            port(&["--port", "many"])
                .unwrap_err()
                .contains("not a number")
        );
        for wrong in ["0", "65536", "99999999999999999999"] {
            assert_eq!(
                port(&["--port", wrong]),
                Err(PORT_RANGE.to_owned()),
                "{wrong}"
            );
        }
        assert!(port(&["--prot", "4000"]).is_err());
        assert_eq!(
            invite_request(&["--device"]),
            Ok((ClientKind::Device, Access::Auto))
        );
        let host = invite_request(&["--host", "--access", "read-only"]);
        assert_eq!(host, Ok((ClientKind::Host, Access::ReadOnly)));
        for (wrong, diagnostic) in [
            (
                &["--device", "--access", "auto"][..],
                "--access goes only with --host.",
            ),
            (
                &["--device", "x"],
                "meta invite does not take x after --device",
            ),
            (&["--bogus"], "meta invite needs --device or --host"),
            (&[], "meta invite needs --device or --host"),
        ] {
            assert_eq!(invite_request(wrong), Err(diagnostic.to_owned()));
        }
        assert_eq!(add_access(&[]), Ok(None));
        assert_eq!(
            add_access(&["--access", "read-only"]),
            Ok(Some(Access::ReadOnly))
        );
        for exposed in [
            &["ABCD-2345"][..],
            &["ABCD-2345", "--access", "auto"],
            &["--access", "auto", "ABCD-2345"],
        ] {
            assert_eq!(add_access(exposed), Err(CODE_ARGUMENT.to_owned()));
        }
        let mistaken = add_access(&["--access", "ABCD-2345"]).unwrap_err();
        assert!(!mistaken.contains("ABCD-2345"), "{mistaken}");
        let unknown = access("meta invite", &["--access", "root"]).unwrap_err();
        assert!(
            unknown.starts_with("\"root\" is not an access level"),
            "{unknown}"
        );
    }
}
