pub fn confine() -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, net::UdpSocket, process::Command};

    #[test]
    fn denies_new_files_sockets_and_processes() {
        File::open("/dev/null").unwrap();
        UdpSocket::bind("127.0.0.1:0").unwrap();
        assert!(Command::new("/usr/bin/true").status().unwrap().success());
        confine().unwrap();
        for denied in [
            File::open("/dev/null").unwrap_err(),
            UdpSocket::bind("127.0.0.1:0").unwrap_err(),
            Command::new("/usr/bin/true").status().unwrap_err(),
        ] {
            assert_eq!(denied.kind(), std::io::ErrorKind::PermissionDenied);
        }
    }
}
