use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::requests::Begins::{self, *};
use crate::store::now_ms;
use crate::t3::iso;
use crate::{
    BrowserAdjust, BrowserFile, BrowserLook, BrowserViewport, CommandOutputFrame, ContentQuery,
    ContentSearch, ContextWindow, Delivery, EarlierItems, FileAsset, FileContents, FileListing,
    FilePatch, FileShell, Handoff, HandoffOption, HostResources, ItemId, Lineage, McpSignInPage,
    Media, ModelChoice, Outgoing, PendingRequest, Permissions, ProjectScript, ProviderLimits,
    Reach, Repository, RequestId, Secret, ServerBrowserTab, SetChoice, Snapshot, Statistics,
    ToolChanges, Turn, TurnDiff, TurnFile, UsageLimits,
};

requests! {
    ThreadCall of Thread answered by crate::Thread as thread {
        [Nothing] Title => title -> String, at_once;
        [Nothing] Worktree => worktree -> Option<PathBuf>, at_once;
        [Nothing] Ended => ended -> bool, at_once;
        [Nothing] Snapshot { reach: Reach } => snapshot_through -> Snapshot, by_service;
        [Nothing] Earlier(cursor: String) => earlier -> EarlierItems, by_service;
        [Nothing] Requests => requests -> Vec<PendingRequest>, at_once;
        [Nothing] Turns => turns -> Vec<Turn>;
        [Nothing] Statistics => statistics -> Statistics;
        [Nothing] Context => context -> Option<ContextWindow>, at_once;
        [Nothing] Model => model -> Option<ModelChoice>, at_once;
        [Nothing] Permissions => permissions -> Option<Permissions>, at_once;
        [Nothing] Record => record -> Value;
        [Nothing] TurnFiles => turn_files -> Vec<(u64, Vec<TurnFile>)>, at_once;
        [Turn(thread.id())] Send { text: String, steer: bool, #[serde(flatten)] outgoing: Outgoing }
            => send_with -> ();
        [Nothing] Stop => stop -> () = command("thread.stop", {});
        [Nothing] Diff { from: u64, to: u64, ignore_whitespace: bool } => diff -> TurnDiff;
        [Nothing] FilePatch { from: u64, to: u64, path: String, ignore_whitespace: bool }
            => file_patch -> FilePatch;
        [Nothing] Revert { turn: u64, restore_files: bool } => revert -> String;
        [Later(thread.id())] Fork { turn: u64, fresh: Option<String> };
        [Later(thread.id())] SideChat(fresh: Option<String>);
        [Nothing] SetPermissions(permissions: Permissions) => set_permissions -> ()
            = command("thread.runtime-mode.set", {"runtimeMode": permissions.mode()});
        [Nothing] SetModel(model: ModelChoice) => set_model -> ();
        [Nothing] SetTools {
            set: SetChoice,
            changes: ToolChanges,
            turned: BTreeMap<String, bool>,
        } => set_tools -> (), by_service;
        [Turn(thread.id())] SendQueuedNow(turn: u64) => send_queued_now -> ();
        [Later(thread.id())] EditQueued { turn: u64, text: String } => edit_queued -> ();
        [Nothing] CancelQueued(turn: u64) => cancel_queued -> ();
        [Nothing] Respond { request: RequestId, decision: String } => respond -> ()
            = command("runtime-request.respond", {"requestId": request, "decision": decision});
        [if thread.answers_live(&request.0) { Nothing } else { Answer(thread.id()) }]
        Answer { request: RequestId, answers: Vec<(String, Vec<String>)> } => answer -> ();
        [Nothing] Dismiss(request: RequestId) => dismiss -> ()
            = command("thread.user-input.dismiss", {"requestId": request});
        [Nothing] AnswerSecret { request: RequestId, values: Vec<(String, Secret)> }
            => answer_secret -> ();
        [Nothing] DeclineSecret(request: RequestId) => decline_secret -> ()
            = on_thread("secrets.answerRequest", {"turnItemId": request, "answer": {"type": "decline"}});
        [Nothing] StartMcpSignIn(server: String) => start_mcp_sign_in -> McpSignInPage;
        [Nothing] FinishMcpSignIn { server: String, provider_thread: String, address: Secret }
            => finish_mcp_sign_in -> u64;
        [Nothing] SetBranch { branch: String, worktree: Option<PathBuf> } => set_branch -> ();
        [Nothing] LinkedThreadEarlier { environment: String, thread: String }
            => linked_thread_earlier -> ();
        [Nothing] LinkedCommandOutput { environment: String, thread: String, item: ItemId }
            => linked_command_output -> CommandOutputFrame;
        [Nothing] StopServer { pid: u32, port: u16 } => stop_server -> ()
            = ask("preview.stopLocalServer", {"pid": pid, "port": port});
        [Nothing] Terminals => terminals -> Vec<String>;
        [Nothing] TerminalOpen { terminal: String, cols: u16, rows: u16 }
            => terminal_open -> ();
        [Nothing] TerminalWrite { terminal: String, data: String }
            => terminal_write -> ()
            = on_thread("terminal.write", {"terminalId": terminal, "data": data});
        [Nothing] TerminalResize { terminal: String, cols: u16, rows: u16 }
            => terminal_resize -> ()
            = on_thread("terminal.resize", {"terminalId": terminal, "cols": cols, "rows": rows});
        [Nothing] TerminalClear(terminal: String) => terminal_clear -> ()
            = on_thread("terminal.clear", {"terminalId": terminal});
        [Nothing] TerminalClose(terminal: String) => terminal_close -> ()
            = on_thread("terminal.close", {"terminalId": terminal, "deleteHistory": true});
        [Nothing] BrowserOpen {
            url: Option<String>,
            viewport: Option<BrowserViewport>,
            look: BrowserLook,
        } => browser_open -> ServerBrowserTab;
        [Nothing] BrowserClose(tab: String) => browser_close -> ()
            = on_thread("preview.close", {"tabId": tab});
        [Nothing] BrowserAdjust { tab: String, adjust: BrowserAdjust }
            => browser_adjust -> ();
        [Nothing] BrowserResize { tab: String, viewport: BrowserViewport }
            => browser_resize -> ()
            = on_thread("preview.resize", {"tabId": tab, "viewport": viewport});
        [Nothing] BrowserInput { connection: String, message: Value }
            => browser_input -> (), by_service;
        [Nothing] BrowserDownload { tab: String, id: String } => browser_download -> FileAsset;
        [Nothing] BrowserUpload { tab: String, chooser: String, files: Vec<BrowserFile> }
            => browser_upload -> ();
        [Nothing] ListFiles(directory: Option<String>) => list_files -> FileListing;
        [Nothing] ReadFile(path: String) => read_file -> FileContents
            = in_folder("projects.readFile", {"relativePath": path, "allowMissing": true});
        [Nothing] WriteFileIf { path: String, contents: String, revision: String } => write_file_if -> ()
            = in_folder("projects.writeFile", {"relativePath": path, "contents": contents, "ifRevisions": [revision]});
        [Nothing] WriteFile { path: String, contents: String } => write_file -> ()
            = in_folder("projects.writeFile", {"relativePath": path, "contents": contents});
        [Nothing] FileShell => file_shell -> FileShell;
        [Nothing] HtmlRenderPage { attachment: String, title: String }
            => html_render_page -> String;
        [Nothing] OpenPath { path: String, editor: String, reveal: bool } => open_path -> ();
        [Nothing] ReadAsset(path: String) => read_asset -> FileAsset;
        [Nothing] ReadMedia(media: Media) => read_media -> FileAsset;
        [if *resume == Some(true) { Turn(thread.id()) } else { Nothing }]
        RecoverFromLimit { resume: Option<bool>, snooze: Option<bool> } => recover_from_limit -> ();
        [Nothing] SearchFiles(query: ContentQuery) => search_files -> ContentSearch;
        [if *enabled { Later(thread.id()) } else { Nothing }]
        SetAutomationEnabled { id: String, created_at: String, enabled: bool }
            => set_automation_enabled -> (), by_service;
        [Later(thread.id())] SetAutomationDelivery { id: String, created_at: String, delivery: Delivery }
            => set_automation_delivery -> (), by_service;
        [Later(thread.id())] RunAutomationNow { id: String, created_at: String }
            => run_automation_now -> (), by_service;
        [Nothing] Visit => visit -> ()
            = command("thread.visit", {"visitedAt": iso(now_ms()), "opened": true});
        [Nothing] Viewed => viewed -> ()
            = command("thread.visit", {"visitedAt": iso(now_ms()), "opened": false});
        [Nothing] RestartSession => restart_session -> ();
        [Nothing] UsageLimits => usage_limits -> Option<UsageLimits>;
        [Nothing] SourceLimits => source_limits -> Vec<ProviderLimits>;
        [Nothing] Editors => editors -> Vec<String>
            = ask("server.getConfig", {}) at "availableEditors";
        [Nothing] OpenInEditor(editor: String) => open_in_editor -> ();
        [Nothing] HostResources => host_resources -> HostResources
            = ask("server.getHostResources", {});
        [Nothing] Repositories => repositories -> Vec<Repository>;
        [Nothing] ProjectScripts => project_scripts -> Vec<ProjectScript>;
        [Nothing] Lineage => lineage -> Lineage;
        [Nothing] MergeBack => merge_back -> ();
        [Nothing] Disconnect => disconnect -> ();
        [Nothing] StopSubagent(subagent: String) => stop_subagent -> ();
        [Nothing] HandoffOptions => handoff_options -> Vec<HandoffOption>;
        [Turn(thread.id())] HandoffStart {
            environment_id: String,
            project_id: Option<String>,
            request: Option<String>,
        } => handoff_start -> Handoff, by_service;
        [Nothing] HandoffCancel => handoff_cancel -> () = on_thread("threadHandoff.cancel", {});
        [Nothing] HandoffDecline(request: String) => handoff_decline -> ()
            = on_thread("threadHandoff.cancel", {"turnItemId": request});
        [Turn(thread.id())] LinkDecline(request: String) => link_decline -> ()
            = on_thread("peerLinks.answerRequest", {"turnItemId": request, "answer": {"type": "decline"}});
        [Nothing] HandoffAdopt => handoff_adopt -> () = on_thread("threadHandoff.adopt", {});
        [Nothing] CancelSetup => cancel_setup -> bool
            = on_thread("worktreeSetup.cancel", {}) at "cancelled";
        [Turn(thread.id())] RetrySetup(turn: u64) => retry_setup -> ();
        [Later(thread.id())] MoveQueued { turn: u64, before: Option<u64> } => move_queued -> ();
    }
}
