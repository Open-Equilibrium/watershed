use super::Thread;
use crate::t3::Socket;

impl Thread {
    pub(crate) async fn preview_tunnel(&self, port: u16) -> Result<Socket, String> {
        self.client.preview_tunnel(port).await
    }
}
