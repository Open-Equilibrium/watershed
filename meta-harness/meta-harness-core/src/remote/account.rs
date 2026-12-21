#[cfg(any(test, target_os = "linux"))]
use std::net::IpAddr;
use std::net::SocketAddr;

#[cfg(target_os = "macos")]
use std::process::Stdio;
#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
const LOOKUP: Duration = Duration::from_secs(5);

pub(crate) fn current_account() -> u32 {
    #[cfg(unix)]
    {
        rustix::process::geteuid().as_raw()
    }
    #[cfg(not(unix))]
    {
        0
    }
}

pub(crate) async fn may_connect(client: SocketAddr, listener: SocketAddr, account: u32) -> bool {
    #[cfg(target_os = "macos")]
    {
        let output = lsof(client).await;
        lsof_owner(&output, client, listener) == Some(account)
    }
    #[cfg(target_os = "linux")]
    {
        tokio::task::spawn_blocking(move || {
            let tcp = std::fs::read_to_string("/proc/net/tcp").unwrap_or_default();
            let tcp6 = std::fs::read_to_string("/proc/net/tcp6").unwrap_or_default();
            proc_owner(&[&tcp, &tcp6], client, listener) == Some(account)
        })
        .await
        .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (client, listener, account);
        true
    }
}

#[cfg(target_os = "macos")]
async fn lsof(client: SocketAddr) -> String {
    let lookup = tokio::process::Command::new("/usr/sbin/lsof")
        .args(["-nP", &format!("-iTCP@{client}"), "-F", "un"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(LOOKUP, lookup).await {
        Ok(Ok(output)) => String::from_utf8_lossy(&output.stdout).into_owned(),
        _ => String::new(),
    }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn lsof_owner(output: &str, client: SocketAddr, listener: SocketAddr) -> Option<u32> {
    let socket = format!("n{client}->{listener}");
    let mut owner = None;
    for line in output.lines().map(str::trim) {
        if line.starts_with('p') {
            owner = None;
        } else if let Some(uid) = line.strip_prefix('u') {
            owner = uid.parse().ok();
        } else if line == socket {
            return owner;
        }
    }
    None
}

#[cfg(any(test, target_os = "linux"))]
pub(crate) fn proc_owner(tables: &[&str], client: SocketAddr, listener: SocketAddr) -> Option<u32> {
    let (client_ends, listener_ends) = (proc_ends(client), proc_ends(listener));
    tables
        .iter()
        .flat_map(|table| table.lines().skip(1))
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            let local = fields.nth(1)?;
            let remote = fields.next()?;
            if !client_ends
                .iter()
                .any(|end| end.eq_ignore_ascii_case(local))
                || !listener_ends
                    .iter()
                    .any(|end| end.eq_ignore_ascii_case(remote))
            {
                return None;
            }
            fields.nth(4)?.parse().ok()
        })
}

#[cfg(any(test, target_os = "linux"))]
fn proc_ends(address: SocketAddr) -> Vec<String> {
    let port = format!("{:04X}", address.port());
    match address.ip() {
        IpAddr::V4(ip) => {
            let v4 = format!("{:08X}", u32::from_le_bytes(ip.octets()));
            vec![
                format!("{v4}:{port}"),
                format!("0000000000000000FFFF0000{v4}:{port}"),
            ]
        }
        IpAddr::V6(ip) => {
            let octets = ip.octets();
            let (words, _) = octets.as_chunks::<4>();
            let words: String = words
                .iter()
                .map(|word| format!("{:08X}", u32::from_le_bytes(*word)))
                .collect();
            vec![format!("{words}:{port}")]
        }
    }
}
