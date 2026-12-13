use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use tokio::net::{TcpListener, TcpStream};

use crate::remote::account::{current_account, may_connect};

use crate::remote::account::{lsof_owner, proc_owner};

fn v4(port: u16) -> SocketAddr {
    SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port)
}

fn v6(port: u16) -> SocketAddr {
    SocketAddr::new(Ipv6Addr::LOCALHOST.into(), port)
}

#[test]
fn lsof_names_the_owner_of_each_connection_to_the_listener() {
    let output =
        "p4242\nu501\nn127.0.0.1:50000->127.0.0.1:3000\np7\nu0\nn127.0.0.1:50001->127.0.0.1:3000\n";
    assert_eq!(lsof_owner(output, v4(50000), v4(3000)), Some(501));
    assert_eq!(lsof_owner(output, v4(50001), v4(3000)), Some(0));
    assert_eq!(lsof_owner(output, v4(50002), v4(3000)), None);
}

#[test]
fn lsof_names_the_owner_of_an_ipv6_connection_to_the_listener() {
    let output = "p4242\nu501\nn[::1]:50000->[::1]:3000\n";
    assert_eq!(lsof_owner(output, v6(50000), v6(3000)), Some(501));
    assert_eq!(lsof_owner(output, v6(50001), v6(3000)), None);
}

#[test]
fn the_proc_table_names_the_uid_of_an_ipv6_loopback_connection() {
    let header = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
    let tcp6 = format!(
        "{header}   0: 00000000000000000000000001000000:C351 00000000000000000000000001000000:0BB8 01 00000000:00000000 00:00000000 00000000   502        0 112 1\n"
    );
    assert_eq!(proc_owner(&[tcp6.as_str()], v6(50001), v6(3000)), Some(502));
    assert_eq!(proc_owner(&[tcp6.as_str()], v6(50002), v6(3000)), None);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn a_relay_listener_admits_ipv6_loopback_connections_from_its_own_account() {
    let listener = TcpListener::bind("[::1]:0").await.unwrap();
    let listening = listener.local_addr().unwrap();
    let _client = TcpStream::connect(listening).await.unwrap();
    let (accepted, peer) = listener.accept().await.unwrap();
    let own = current_account();
    assert!(
        may_connect(peer, listening, own).await,
        "the account that runs the listener may connect over ::1"
    );
    assert!(
        !may_connect(peer, listening, own + 1).await,
        "another account is refused over ::1"
    );
    drop(accepted);
}

#[test]
fn a_connection_lsof_prints_without_an_owner_has_none() {
    let output = "p4242\nn127.0.0.1:50000->127.0.0.1:3000\n";
    assert_eq!(lsof_owner(output, v4(50000), v4(3000)), None);
}

#[test]
fn the_proc_tables_name_the_uid_of_each_connection_in_both_families() {
    let header = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
    let tcp = format!(
        "{header}   0: 0100007F:C350 0100007F:0BB8 01 00000000:00000000 00:00000000 00000000   501        0 111 1\n"
    );
    let tcp6 = format!(
        "{header}   0: 0000000000000000FFFF00000100007F:C351 0000000000000000FFFF00000100007F:0BB8 01 00000000:00000000 00:00000000 00000000   502        0 112 1\n"
    );
    let tables = [tcp.as_str(), tcp6.as_str()];
    assert_eq!(proc_owner(&tables, v4(50000), v4(3000)), Some(501));
    assert_eq!(proc_owner(&tables, v4(50001), v4(3000)), Some(502));
    assert_eq!(proc_owner(&tables, v4(50002), v4(3000)), None);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn a_relay_listener_admits_only_connections_from_its_own_account() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let listening = listener.local_addr().unwrap();
    let _client = TcpStream::connect(listening).await.unwrap();
    let (accepted, peer) = listener.accept().await.unwrap();
    let own = current_account();
    assert!(
        may_connect(peer, listening, own).await,
        "the account that runs the listener may connect"
    );
    assert!(
        !may_connect(peer, listening, own + 1).await,
        "another account is refused"
    );
    assert!(
        !may_connect(v4(1), listening, own).await,
        "a connection whose owner cannot be read is refused"
    );
    drop(accepted);
}
