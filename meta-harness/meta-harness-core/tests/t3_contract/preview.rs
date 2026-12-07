use super::*;
use tokio::io::AsyncWriteExt;

fn serve_hello(listener: tokio::net::TcpListener) {
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut request = [0u8; 4096];
                let _ = socket.read(&mut request).await;
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\nconnection: close\r\n\r\nhello host",
                    )
                    .await;
            });
        }
    });
}

async fn get(port: u16) -> String {
    get_at(("127.0.0.1", port)).await
}

async fn get_at(address: (&str, u16)) -> String {
    let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
    socket
        .write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = Vec::new();
    socket.read_to_end(&mut answer).await.unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_relays_the_named_loopback_port_of_the_threads_host_and_refuses_another() {
    let (_dir, repo, home) = fixture();
    let (service, local) = start_service(&home).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Preview a dev server",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    let named = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let named_port = named.local_addr().unwrap().port();
    serve_hello(named);
    let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other_port = other.local_addr().unwrap().port();
    serve_hello(other);

    let preview = thread.preview(named_port, 0).await.unwrap();
    let relay_port = preview.local_port();
    let answer = get(relay_port).await;
    assert!(answer.ends_with("hello host"), "{answer}");

    let refused = thread
        .preview_stream("probe", other_port)
        .await
        .err()
        .expect("a port the preview does not name is refused");
    assert!(refused.contains("names port"), "{refused}");

    drop(preview);
    settle(&relay_port, "the relay closed", |port| async move {
        tokio::net::TcpStream::connect(("127.0.0.1", *port))
            .await
            .is_err()
            .then_some(())
    })
    .await;
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_bounds_its_connections_and_writes_and_closes_its_tunnels() {
    let (_dir, repo, home) = fixture();
    let (service, local) = start_service(&home).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Bound a preview",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    let free = free_port();
    thread.preview_open(free).await.unwrap();
    let nothing = thread
        .preview_stream("nothing", free)
        .await
        .err()
        .expect("nothing listens on the port");
    assert!(nothing.contains("Nothing listens"), "{nothing}");

    let idle = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let idle_port = idle.local_addr().unwrap().port();
    let held = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((socket, _)) = idle.accept().await {
            sockets.push(socket);
        }
    });
    let preview = thread.preview(idle_port, 0).await.unwrap();
    assert_eq!(
        thread.preview_open(0).await.unwrap_err(),
        "Port 0 is no port to preview."
    );

    let mut open = Vec::new();
    for n in 0..32 {
        open.push(
            thread
                .preview_stream(&format!("bulk-{n}"), idle_port)
                .await
                .unwrap(),
        );
    }
    let full = thread
        .preview_stream("bulk-32", idle_port)
        .await
        .err()
        .expect("a 33rd connection is refused");
    assert!(full.contains("At most 32"), "{full}");
    let oversized = vec![0u8; 64 * 1024 + 1];
    let large = thread
        .preview_write("bulk-0", &oversized)
        .await
        .unwrap_err();
    assert!(large.contains("larger than the limit"), "{large}");

    drop(open.pop());
    settle(&thread, "a freed place opens again", |thread| async move {
        thread
            .preview_stream("bulk-32", idle_port)
            .await
            .ok()
            .map(|_| ())
    })
    .await;

    preview.close().await.unwrap();
    let closed = thread.preview_write("bulk-0", b"late").await.unwrap_err();
    assert_eq!(closed, "This preview connection is closed.");
    held.abort();
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_is_refused_while_the_tunnel_is_turned_off_on_the_host() {
    let (_dir, repo, home) = fixture();
    let state = home.join("t3").join("userdata");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("settings.json"),
        r#"{"enablePreviewTunnel": false}"#,
    )
    .unwrap();
    let (service, local) = start_service(&home).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Preview with the tunnel off",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    let target = free_port();
    thread.preview_open(target).await.unwrap();
    let refused = thread
        .preview_stream("off", target)
        .await
        .err()
        .expect("the tunnel is off, so the preview is refused");
    assert_eq!(
        refused,
        "The preview tunnel is turned off on this T3 Code server."
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_holds_its_loopback_ports_while_it_runs_and_relays_ipv6() {
    let (_dir, repo, home) = fixture();
    let (service, local) = start_service(&home).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Preview over IPv6",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    let named = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let named_port = named.local_addr().unwrap().port();
    serve_hello(named);

    let preview = thread.preview(named_port, 0).await.unwrap();
    let relay_port = preview.local_port();
    let answer = get_at(("::1", relay_port)).await;
    assert!(answer.ends_with("hello host"), "{answer}");
    let taken = tokio::net::TcpListener::bind(("::1", relay_port))
        .await
        .expect_err("the relay holds ::1 while it runs");
    assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse);
    drop(preview);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_is_refused_while_a_listener_holds_the_port_on_a_loopback_address() {
    let (_dir, repo, home) = fixture();
    let (service, local) = start_service(&home).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Preview past a busy port",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    for held in ["0.0.0.0:0", "[::]:0", "[::1]:0"] {
        let taken = tokio::net::TcpListener::bind(held).await.unwrap();
        let listen = taken.local_addr().unwrap().port();
        let refused = thread
            .preview(listen, listen)
            .await
            .err()
            .expect("a listener holds the port");
        assert!(refused.contains("not free"), "{refused}");
        drop(taken);
    }
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_nobody_reads_pauses_its_server_instead_of_truncating() {
    let (_dir, repo, home) = fixture();
    let (service, local) = start_service(&home).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Preview a large response",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    const TOTAL: usize = 96 * 1024 * 1024;
    let written = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let named_port = server.local_addr().unwrap().port();
    let counter = written.clone();
    tokio::spawn(async move {
        let (mut socket, _) = server.accept().await.unwrap();
        let mut request = [0u8; 4096];
        let _ = socket.read(&mut request).await;
        let head =
            format!("HTTP/1.1 200 OK\r\ncontent-length: {TOTAL}\r\nconnection: close\r\n\r\n");
        socket.write_all(head.as_bytes()).await.unwrap();
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..TOTAL / chunk.len() {
            if socket.write_all(&chunk).await.is_err() {
                return;
            }
            counter.fetch_add(chunk.len(), std::sync::atomic::Ordering::SeqCst);
        }
    });

    let preview = thread.preview(named_port, 0).await.unwrap();
    let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", preview.local_port()))
        .await
        .unwrap();
    socket
        .write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut last = 0;
    let mut still = 0;
    while still < 4 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = written.load(std::sync::atomic::Ordering::SeqCst);
        still = if now == last { still + 1 } else { 0 };
        last = now;
    }
    assert!(
        last < TOTAL / 4,
        "the server kept writing into an unread tunnel: {last} bytes"
    );

    let mut answer = Vec::new();
    socket.read_to_end(&mut answer).await.unwrap();
    let body = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|end| answer.len() - (end + 4))
        .unwrap_or_default();
    assert_eq!(body, TOTAL, "the response arrived truncated");
    drop(preview);
    service.stop().await;
}
