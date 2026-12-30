use super::{Thread, decode, editor_ids};
use crate::api::ThreadCall;
use crate::host::scheduled_tasks::{self, Allowed};
use serde_json::{Value, json};

impl Thread {
    pub(crate) async fn forward(&self, call: &ThreadCall) -> Result<Value, String> {
        use ThreadCall::*;
        let id = &self.id;
        let (tag, payload) = match call {
            Visit => {
                let visited = crate::t3::iso(crate::store::now_ms());
                return self
                    .forward_command(json!({
                        "type":"thread.visit", "visitedAt":visited, "opened":true
                    }))
                    .await;
            }
            Respond { request, decision } => {
                return self
                    .forward_command(json!({
                        "type":"runtime-request.respond", "requestId":request, "decision":decision
                    }))
                    .await;
            }
            Dismiss(request) => {
                return self
                    .forward_command(json!({
                        "type":"thread.user-input.dismiss", "requestId":request
                    }))
                    .await;
            }
            HandoffOptions => {
                let reply = self
                    .client
                    .call("threadHandoff.options", json!({"threadId":id}))
                    .await?;
                return Ok(json!(decode::<Vec<crate::HandoffOption>>(
                    reply["options"].clone()
                )?));
            }
            HandoffCancel => ("threadHandoff.cancel", json!({"threadId":id})),
            HandoffDecline(request) => (
                "threadHandoff.cancel",
                json!({"threadId":id,"turnItemId":request}),
            ),
            LinkDecline(request) => (
                "peerLinks.answerRequest",
                json!({"threadId":id,"turnItemId":request,"answer":{"type":"decline"}}),
            ),
            HandoffAdopt => ("threadHandoff.adopt", json!({"threadId":id})),
            LinkedThreadEarlier {
                environment,
                thread,
            } => return Ok(json!(self.linked_thread_earlier(environment, thread)?)),
            StopServer { pid, port } => ("preview.stopLocalServer", json!({"pid":pid,"port":port})),
            SetAutomationEnabled { .. } | SetAutomationDelivery { .. } => {
                return self.change_automation(call, &|_| Ok(())).await;
            }
            Editors => {
                return Ok(json!(editor_ids(
                    &self.client.call("server.getConfig", json!({})).await?
                )));
            }
            OpenInEditor(editor) => (
                "shell.openInEditor",
                json!({"cwd":self.folder(),"editor":editor}),
            ),
            HostResources => {
                return Ok(json!(
                    self.client
                        .read::<super::HostResources>("server.getHostResources", json!({}))
                        .await?
                ));
            }
            TerminalOpen {
                terminal,
                cols,
                rows,
            } => (
                "terminal.open",
                self.terminal_launch(terminal, *cols, *rows),
            ),
            TerminalWrite { terminal, data } => (
                "terminal.write",
                json!({"threadId":id,"terminalId":terminal,"data":data}),
            ),
            TerminalResize {
                terminal,
                cols,
                rows,
            } => (
                "terminal.resize",
                json!({"threadId":id,"terminalId":terminal,"cols":cols,"rows":rows}),
            ),
            TerminalClear(terminal) => (
                "terminal.clear",
                json!({"threadId":id,"terminalId":terminal}),
            ),
            TerminalClose(terminal) => (
                "terminal.close",
                json!({"threadId":id,"terminalId":terminal,"deleteHistory":true}),
            ),
            BrowserAdjust { tab, adjust } => {
                let mut payload = json!(adjust);
                payload["threadId"] = json!(id);
                payload["tabId"] = json!(tab);
                ("preview.adjust", payload)
            }
            BrowserResize { tab, viewport } => (
                "preview.resize",
                json!({"threadId":id,"tabId":tab,"viewport":viewport}),
            ),
            BrowserClose(tab) => ("preview.close", json!({"threadId":id,"tabId":tab})),
            _ => return Err("This thread operation cannot be forwarded.".into()),
        };
        self.client.call(tag, payload).await?;
        Ok(Value::Null)
    }

    pub(crate) async fn change_automation(
        &self,
        call: &ThreadCall,
        allowed: Allowed<'_>,
    ) -> Result<Value, String> {
        use ThreadCall::{SetAutomationDelivery, SetAutomationEnabled};
        let (SetAutomationEnabled { id, created_at, .. }
        | SetAutomationDelivery { id, created_at, .. }) = call
        else {
            return Err("This call changes no automation.".into());
        };
        let list = self.task_list().await?;
        let task = scheduled_tasks::created(&list, (id, created_at), &json!(self.id), allowed)?;
        match call {
            SetAutomationDelivery { delivery, .. } => self.set_delivery(task, *delivery).await?,
            SetAutomationEnabled { enabled, .. } => {
                scheduled_tasks::set_enabled(&self.client, task, *enabled).await?;
            }
            _ => {}
        }
        Ok(Value::Null)
    }

    async fn forward_command(&self, command: Value) -> Result<Value, String> {
        self.dispatch(command).await?;
        Ok(Value::Null)
    }
}
