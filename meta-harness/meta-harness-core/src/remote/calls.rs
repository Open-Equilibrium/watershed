use crate::api::{self, Call, HostCall, HostsCall};
use crate::hosts::{Access, ClientKind};
use base64::Engine as _;

use crate::{Attachment, AttachmentKind, HostThread};

use super::Host;

impl Host {
    pub async fn agent_announcements(&self) -> Result<crate::remote::Stream<()>, String> {
        self.items(api::Stream::AgentAnnouncements).await
    }

    pub async fn thread_changes(&self) -> Result<crate::remote::Stream<()>, String> {
        self.items(api::Stream::ThreadChanges).await
    }

    pub async fn provider_setup(
        &self,
        instance: &str,
    ) -> Result<crate::Watch<crate::ProviderSetup>, String> {
        self.watch(api::Stream::ProviderSetup(instance.to_owned()))
            .await
    }

    pub async fn notices(&self) -> Result<crate::Watch<crate::HostNotices>, String> {
        self.watch(api::Stream::HostNotices).await
    }

    pub async fn watch_workflows(&self) -> Result<crate::Watch<crate::WorkflowInbox>, String> {
        self.watch(api::Stream::Workflows).await
    }

    pub async fn watch_scheduled_tasks(
        &self,
    ) -> Result<crate::Watch<crate::ScheduledTasks>, String> {
        self.watch(api::Stream::ScheduledTasks).await
    }

    pub async fn threads(&self) -> Result<Vec<HostThread>, String> {
        let mut known = self.inner.threads.lock().await;
        let since = Call::Host(HostCall::ThreadsSince(known.revision()));
        let news = self.call(since).await?;
        Ok(known.take(news))
    }

    pub async fn upload_attachment(
        &self,
        kind: AttachmentKind,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<Attachment, String> {
        self.call(HostCall::UploadAttachment {
            kind,
            name: name.to_owned(),
            mime_type: mime_type.to_owned(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
        .await
    }

    pub async fn invite(&self, kind: ClientKind, access: Access) -> Result<String, String> {
        self.call(Call::Invite { kind, access }).await
    }

    pub async fn host_add(
        &self,
        address: &str,
        code: &str,
        access: Option<Access>,
    ) -> Result<(String, Access), String> {
        self.call(HostsCall::Add {
            address: address.to_owned(),
            code: code.to_owned().into(),
            access,
        })
        .await
    }
}
