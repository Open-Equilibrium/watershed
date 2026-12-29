use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Mutex;

use meta_harness_core::{Access, ClientKind, Service, remote};

use super::t3::{Home, config, scripted_agent, stop};
use crate::api::hosts::{
    BridgeReach, client_name, pair_with, reach_local_agent_host, reach_remote_with, tag,
};
use crate::api::session::{AgentHost, RUNTIME};
use crate::keys::{DeviceTokens, Tokens};

#[derive(Default)]
pub(super) struct Memory(Mutex<HashMap<String, String>>);

impl Tokens for Memory {
    fn read(&self, address: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(address).cloned())
    }

    fn write(&self, address: &str, token: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .insert(address.to_owned(), token.to_owned());
        Ok(())
    }

    fn delete(&self, address: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(address);
        Ok(())
    }
}

#[test]
fn saved_pairing_identifies_an_offline_host_until_forgotten() {
    let saved = Memory::default();
    let pairing = || crate::api::hosts::saved_pairing_with(&saved, "offline");
    saved.write("offline", "first").unwrap();
    assert_eq!(pairing().unwrap(), Some(liquid_core::link_of("first")));
    saved.delete("offline").unwrap();
    assert_eq!(pairing().unwrap(), None);
    saved.write("offline", "second").unwrap();
    assert_eq!(pairing().unwrap(), Some(liquid_core::link_of("second")));
}

fn start(home: &Path) -> Service {
    RUNTIME
        .block_on(Service::start_with_remote(
            config(home, vec![scripted_agent()]),
            Some(vec![Ipv4Addr::LOCALHOST.into()]),
        ))
        .expect("the service starts")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("a loopback port")
        .local_addr()
        .expect("its address")
        .port()
}

fn remote_on_free(local: &remote::Host) -> u16 {
    for _ in 0..5 {
        let port = free_port();
        match RUNTIME.block_on(local.remote_on(port)) {
            Ok(_) => return port,
            Err(error) if error.contains("already in use") => continue,
            Err(error) => panic!("remote access turns on: {error}"),
        }
    }
    panic!("no free port for remote access");
}

const CLIENT: &str = "liquid-studio-s-mac";

pub(super) struct Remote {
    pub(super) service: Service,
    pub(super) local: remote::Host,
    pub(super) url: String,
    port: u16,
    pub(super) home: Home,
}

impl Remote {
    pub(super) fn new(name: &str) -> Self {
        let home = Home::new(name);
        std::fs::write(home.0.join("liq"), "").expect("the host's liq");
        let service = start(&home.0);
        let local = RUNTIME.block_on(remote::Host::connect(&home.0, "test"));
        let local = local.expect("a local client connects");
        let port = remote_on_free(&local);
        Self {
            service,
            local,
            url: format!("ws://127.0.0.1:{port}"),
            port,
            home,
        }
    }

    pub(super) fn code(&self, kind: ClientKind) -> String {
        let code = RUNTIME.block_on(self.local.invite(kind, Access::Auto));
        code.expect("a code")
    }
}

#[test]
fn agent_hosts_pair_connect_reach_and_are_forgotten_here_only() {
    let remote = Remote::new("pairs");
    let (local, url) = (&remote.local, remote.url.as_str());
    let folder = Some(remote.home.0.display().to_string());
    let here = || reach_local_agent_host(folder.clone());
    assert_eq!(here(), Ok(BridgeReach::Connected));
    let tokens = Memory::default();
    let kept = || tokens.read(url).unwrap();
    assert!(pair_with(&tokens, url, "AAAA-AAAA", CLIENT).is_err());
    assert_eq!(kept(), None, "a refused pairing keeps nothing");
    let pair = || pair_with(&tokens, url, &remote.code(ClientKind::Device), CLIENT);
    let pairing = pair().expect("the device pairs");
    assert!(!pairing.host.is_empty());
    assert_eq!(pairing.client, CLIENT);
    let token = kept().expect("the token is filed under the address");
    assert!(
        pair().is_err(),
        "an address that holds a token stays paired"
    );
    assert_eq!(kept().as_ref(), Some(&token));

    let reach = || reach_remote_with(&tokens, url);
    assert_eq!(reach(), Ok(BridgeReach::Connected));
    let host = AgentHost::connect_remote_with(&tokens, url).expect("Liquid connects");
    assert!(!host.environment_name().unwrap().is_empty());
    assert!(!host.environment_machine().unwrap().is_empty());
    let id = host.environment_id().unwrap();
    assert!(!id.is_empty());
    assert_eq!(host.environment_id(), Ok(id), "the id is stable");

    RUNTIME.block_on(local.remote_off()).expect("it turns off");
    assert_eq!(reach(), Ok(BridgeReach::Offline));
    tokens.delete(url).unwrap();
    assert!(reach().is_err(), "no token, no reach");
    assert!(AgentHost::connect_remote_with(&tokens, url).is_err());
    let on = RUNTIME.block_on(local.remote_on(remote.port));
    on.expect("remote access turns on");
    let connect = || RUNTIME.block_on(remote::Host::connect_to(url, &token, "test"));
    connect().expect("the host keeps the device paired");
    let revoked = RUNTIME.block_on(local.revoke_client(CLIENT));
    revoked.expect("the device is revoked by name");
    assert!(connect().is_err());
    stop(remote.service);
    assert_eq!(here(), Ok(BridgeReach::Offline));
}

#[test]
fn a_host_of_another_version_says_which_side_is_older() {
    use std::io::{BufRead, BufReader, Write};
    for (speaks, reach) in [
        ("1", BridgeReach::HostOlder),
        ("4000000000", BridgeReach::HostNewer),
    ] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let peer = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let asked = BufReader::new(socket.try_clone().unwrap()).lines();
            assert!(asked.map_while(Result::ok).any(|line| line.is_empty()));
            write!(
                socket,
                "HTTP/1.1 426 Upgrade Required\r\nmeta-harness-api: {speaks}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            )
            .unwrap();
        });
        let tokens = Memory::default();
        tokens.write(&url, "token").unwrap();
        assert_eq!(reach_remote_with(&tokens, &url), Ok(reach));
        peer.join().unwrap();
    }
}

#[test]
fn a_device_pairs_under_liquid_the_computer_name_and_its_own_tag() {
    let name = |computer: &str| client_name(computer, "3f2a");
    let long = "a".repeat(100);
    let split = format!("{} bee", &long[..51]);
    for (computer, slug) in [
        ("Studio's Mac", "studio-s-mac"),
        ("  Lab   Mac mini ", "lab-mac-mini"),
        (&long, &long[..52]),
        (&split, &long[..51]),
    ] {
        assert_eq!(name(computer), Ok(format!("liquid-{slug}-3f2a")));
    }
    assert!(name(" !! ").is_err(), "a computer with no name cannot pair");
    let drawn = tag().unwrap();
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    assert!(drawn.len() == 4 && drawn.bytes().all(hex), "{drawn}");
}

#[test]
fn a_host_pairing_is_refused_as_a_device_and_its_token_is_not_a_device_token() {
    let remote = Remote::new("refused");
    let url = remote.url.as_str();
    let tokens = Memory::default();
    let refused = pair_with(&tokens, url, &remote.code(ClientKind::Host), CLIENT);
    assert_eq!(
        refused.unwrap_err(),
        format!(
            "That code pairs a host, not a device: enter a code from meta invite --device instead. The host keeps this device paired as {CLIENT}; run meta host revoke {CLIENT} there to remove that pairing."
        )
    );
    assert_eq!(tokens.read(url).unwrap(), None);
    let code = remote.code(ClientKind::Host);
    let pairing = RUNTIME.block_on(remote::pair(url, &code, "liquid-studio-s-token"));
    let token = pairing.expect("the host pairs").token;
    tokens.write(url, &token).unwrap();
    let reached = reach_remote_with(&tokens, url);
    assert!(reached.is_err(), "it may not make a device's call");
    stop(remote.service);
}

#[test]
#[ignore = "needs the operating system's keychain"]
fn the_keychain_keeps_a_device_token_under_its_address() {
    let address = "ws://liquid-bridge-test.invalid:3774";
    let keys = DeviceTokens {};
    keys.delete(address).unwrap();
    assert_eq!(keys.read(address).unwrap(), None);
    keys.write(address, "token").unwrap();
    assert_eq!(keys.read(address).unwrap(), Some("token".to_owned()));
    keys.delete(address).unwrap();
    assert_eq!(keys.read(address).unwrap(), None);
}

#[test]
fn a_remote_hosts_thread_listing_is_not_taken_as_this_computers() {
    let listing = super::LISTING.lock();
    let _listing = listing.unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::threads::forget();
    let remote = Remote::new("listing");
    let tokens = Memory::default();
    let code = remote.code(ClientKind::Device);
    pair_with(&tokens, &remote.url, &code, CLIENT).expect("the device pairs");
    let host = AgentHost::connect_remote_with(&tokens, &remote.url);
    let host = host.expect("Liquid connects");
    host.threads().expect("the remote host lists its threads");
    assert!(crate::threads::listing().is_none(), "it ends no grant here");
    stop(remote.service);
}
