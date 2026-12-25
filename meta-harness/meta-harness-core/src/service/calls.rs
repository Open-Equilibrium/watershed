use std::path::Path;

use serde_json::Value;

use super::to;
use crate::Thread;
use crate::api::{AgentsCall, GitCall, HostCall, ProjectCall, ThreadCall};
use crate::host::scheduled_tasks::TaskChange;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Begins<'a> {
    Nothing,
    Turn(&'a str),
    Answer(&'a str),
    Routine(&'a str),
    Workflow(&'a str),
    Checked,
}

pub(crate) fn in_thread<'a>(thread: &'a Thread, call: &'a ThreadCall) -> Begins<'a> {
    match call {
        ThreadCall::Send { .. }
        | ThreadCall::SendQueuedNow(_)
        | ThreadCall::RetrySetup(_)
        | ThreadCall::HandoffStart { .. }
        | ThreadCall::LinkDecline(_) => Begins::Turn(thread.id()),
        ThreadCall::RecoverFromLimit { resume, .. } if *resume == Some(true) => {
            Begins::Turn(thread.id())
        }
        ThreadCall::RecoverFromLimit { .. } => Begins::Nothing,
        ThreadCall::Answer { request, .. } if thread.answers_live(request) => Begins::Nothing,
        ThreadCall::Answer { .. } => Begins::Answer(thread.id()),
        ThreadCall::RunAutomationNow(id) => Begins::Routine(id),
        ThreadCall::Title
        | ThreadCall::Worktree
        | ThreadCall::Ended
        | ThreadCall::Snapshot { .. }
        | ThreadCall::Earlier(_)
        | ThreadCall::Requests
        | ThreadCall::Turns
        | ThreadCall::Statistics
        | ThreadCall::Context
        | ThreadCall::Model
        | ThreadCall::Permissions
        | ThreadCall::Record
        | ThreadCall::TurnFiles
        | ThreadCall::Stop
        | ThreadCall::Diff { .. }
        | ThreadCall::FilePatch { .. }
        | ThreadCall::Revert { .. }
        | ThreadCall::Fork { .. }
        | ThreadCall::SideChat(_)
        | ThreadCall::SetPermissions(_)
        | ThreadCall::SetModel(_)
        | ThreadCall::SetTools { .. }
        | ThreadCall::EditQueued { .. }
        | ThreadCall::CancelQueued(_)
        | ThreadCall::Respond { .. }
        | ThreadCall::Dismiss(_)
        | ThreadCall::AnswerSecret { .. }
        | ThreadCall::DeclineSecret(_)
        | ThreadCall::StartMcpSignIn(_)
        | ThreadCall::FinishMcpSignIn { .. }
        | ThreadCall::SetBranch { .. }
        | ThreadCall::LinkedThreadEarlier { .. }
        | ThreadCall::LinkedCommandOutput { .. }
        | ThreadCall::StopServer { .. }
        | ThreadCall::Terminals
        | ThreadCall::TerminalOpen { .. }
        | ThreadCall::TerminalWrite { .. }
        | ThreadCall::TerminalResize { .. }
        | ThreadCall::TerminalClear(_)
        | ThreadCall::TerminalClose(_)
        | ThreadCall::PreviewOpen(_)
        | ThreadCall::PreviewWrite { .. }
        | ThreadCall::PreviewClose
        | ThreadCall::BrowserOpen { .. }
        | ThreadCall::BrowserClose(_)
        | ThreadCall::BrowserAdjust { .. }
        | ThreadCall::BrowserResize { .. }
        | ThreadCall::BrowserInput { .. }
        | ThreadCall::BrowserDownload { .. }
        | ThreadCall::BrowserUpload { .. }
        | ThreadCall::ListFiles(_)
        | ThreadCall::ReadFile(_)
        | ThreadCall::WriteFile { .. }
        | ThreadCall::FileShell
        | ThreadCall::HtmlRenderPage { .. }
        | ThreadCall::OpenPath { .. }
        | ThreadCall::ReadAsset(_)
        | ThreadCall::ReadAssetPart { .. }
        | ThreadCall::ReadMedia(_)
        | ThreadCall::SearchFiles(_)
        | ThreadCall::SetAutomationEnabled { .. }
        | ThreadCall::SetAutomationDelivery { .. }
        | ThreadCall::Visit
        | ThreadCall::RestartSession
        | ThreadCall::UsageLimits
        | ThreadCall::SourceLimits
        | ThreadCall::Editors
        | ThreadCall::OpenInEditor(_)
        | ThreadCall::HostResources
        | ThreadCall::Repositories
        | ThreadCall::ProjectScripts
        | ThreadCall::Lineage
        | ThreadCall::MergeBack
        | ThreadCall::Disconnect
        | ThreadCall::StopSubagent(_)
        | ThreadCall::HandoffOptions
        | ThreadCall::HandoffCancel
        | ThreadCall::HandoffDecline(_)
        | ThreadCall::HandoffAdopt
        | ThreadCall::CancelSetup
        | ThreadCall::MoveQueued { .. } => Begins::Nothing,
    }
}

pub(crate) fn in_project(call: &ProjectCall) -> Begins<'_> {
    match call {
        ProjectCall::Start(_) => Begins::Checked,
        ProjectCall::Threads
        | ProjectCall::Find
        | ProjectCall::Open(_)
        | ProjectCall::OnlyThreadInWorktree(_)
        | ProjectCall::Delete { .. }
        | ProjectCall::DeleteUnused(_)
        | ProjectCall::Archive { .. }
        | ProjectCall::Rename { .. }
        | ProjectCall::Change { .. }
        | ProjectCall::MoveThread { .. } => Begins::Nothing,
    }
}

pub(crate) fn on_host(call: &HostCall) -> Begins<'_> {
    match call {
        HostCall::ChangeTask { change, .. } => match change {
            TaskChange::RunNow => Begins::Checked,
            TaskChange::Enabled(_)
            | TaskChange::Delivery(_)
            | TaskChange::Edit(_)
            | TaskChange::Delete => Begins::Nothing,
        },
        HostCall::AnswerWorkflow { run_id, .. } | HostCall::ResumeWorkflow(run_id) => {
            Begins::Workflow(run_id)
        }
        HostCall::Status
        | HostCall::Providers
        | HostCall::EnvironmentName
        | HostCall::EnvironmentMachine
        | HostCall::Editors
        | HostCall::EnvironmentId
        | HostCall::UnfinishedMoves
        | HostCall::FinishMove(_)
        | HostCall::TextGenerationModel
        | HostCall::SetTextGenerationModel(_)
        | HostCall::SourceControlWriterModel
        | HostCall::SetSourceControlWriterModel(_)
        | HostCall::FallbackModel
        | HostCall::SetFallbackModel(_)
        | HostCall::ModelFallback { .. }
        | HostCall::Favorites
        | HostCall::SetFavorites(_)
        | HostCall::HostSettings
        | HostCall::UpdateHostSettings(_)
        | HostCall::ProjectSettings { .. }
        | HostCall::UpdateProjectSettings { .. }
        | HostCall::ProviderStatuses
        | HostCall::UpdateProvider(_)
        | HostCall::ChangeProvider { .. }
        | HostCall::InstallProvider(_)
        | HostCall::CancelInstall { .. }
        | HostCall::StartSignIn { .. }
        | HostCall::AcceptSignIn { .. }
        | HostCall::FinishSignIn { .. }
        | HostCall::CancelSignIn { .. }
        | HostCall::SignOut(_)
        | HostCall::ForceStop(_)
        | HostCall::AddTask(_)
        | HostCall::TaskProjects
        | HostCall::TaskWebhook(_)
        | HostCall::RenewTaskWebhook(_)
        | HostCall::TaskDeliveries(_)
        | HostCall::TaskRequest { .. }
        | HostCall::ToolApprovals
        | HostCall::RevokeToolApprovals(_)
        | HostCall::RefreshProvider(_)
        | HostCall::Usage { .. }
        | HostCall::UsageLimits { .. }
        | HostCall::UsagePrices
        | HostCall::SetUsagePrices(_)
        | HostCall::SetUsageAccess { .. }
        | HostCall::UseResetCredit { .. }
        | HostCall::LimitSources
        | HostCall::AddLimitSource(_)
        | HostCall::RemoveLimitSource(_)
        | HostCall::Workflows
        | HostCall::WorkflowRun(_)
        | HostCall::CancelWorkflow(_)
        | HostCall::WorkflowDefinitions
        | HostCall::SaveWorkflowDefinition { .. }
        | HostCall::DeleteWorkflowDefinition(_)
        | HostCall::Catalog { .. }
        | HostCall::Projects
        | HostCall::GitProjects
        | HostCall::GitHubStatus
        | HostCall::GitHubAccounts
        | HostCall::SetGitHubAccount(_)
        | HostCall::SetGitHubHost { .. }
        | HostCall::LookupRepository { .. }
        | HostCall::ThreadsSince(_)
        | HostCall::SearchThreads { .. }
        | HostCall::CloneProject { .. }
        | HostCall::AddProject { .. }
        | HostCall::UploadAttachment { .. }
        | HostCall::DiscardAttachment(_)
        | HostCall::StorePastedKey { .. } => Begins::Nothing,
    }
}

pub(crate) fn of_agent(call: &AgentsCall) -> Begins<'_> {
    match call {
        AgentsCall::Create(_) | AgentsCall::Mention { .. } => Begins::Checked,
        AgentsCall::List
        | AgentsCall::Remove(_)
        | AgentsCall::Routines(_)
        | AgentsCall::AddRoutine { .. }
        | AgentsCall::RemoveRoutine { .. }
        | AgentsCall::Update { .. }
        | AgentsCall::Instructions(_)
        | AgentsCall::SetInstructions { .. }
        | AgentsCall::Changes(_)
        | AgentsCall::Undo { .. }
        | AgentsCall::Apply { .. }
        | AgentsCall::Mentions(_) => Begins::Nothing,
    }
}

pub(super) async fn thread_call(thread: &Thread, call: ThreadCall) -> Result<Value, String> {
    use crate::RequestId;
    match call {
        ThreadCall::Title => to(thread.title()),
        ThreadCall::Worktree => to(thread.worktree()),
        ThreadCall::Ended => to(thread.ended()),
        ThreadCall::Turns => to(thread.turns()),
        ThreadCall::Statistics => to(thread.statistics().await?),
        ThreadCall::Context => to(thread.context()),
        ThreadCall::Model => to(thread.model()),
        ThreadCall::Permissions => to(thread.permissions()),
        ThreadCall::Record => to(thread.record().await?),
        ThreadCall::TurnFiles => to(thread.turn_files()),
        ThreadCall::Send {
            text,
            steer,
            outgoing,
        } => to(thread.send_with(&text, steer, outgoing).await?),
        ThreadCall::Stop => to(thread.stop().await?),
        ThreadCall::Diff {
            from,
            to: until,
            ignore_whitespace,
        } => to(thread.diff(from, until, ignore_whitespace).await?),
        ThreadCall::FilePatch {
            from,
            to: until,
            ignore_whitespace,
            path,
        } => to(thread
            .file_patch(from, until, &path, ignore_whitespace)
            .await?),
        ThreadCall::Revert {
            turn,
            restore_files,
        } => to(thread.revert(turn, restore_files).await?),
        ThreadCall::SetPermissions(permissions) => to(thread.set_permissions(permissions).await?),
        ThreadCall::SetModel(model) => to(thread.set_model(&model).await?),
        ThreadCall::SendQueuedNow(turn) => to(thread.send_queued_now(turn).await?),
        ThreadCall::EditQueued { turn, text } => to(thread.edit_queued(turn, &text).await?),
        ThreadCall::CancelQueued(turn) => to(thread.cancel_queued(turn).await?),
        ThreadCall::Answer { request, answers } => {
            to(thread.answer(&RequestId(request), &answers).await?)
        }
        ThreadCall::AnswerSecret { request, values } => {
            to(thread.answer_secret(&RequestId(request), values).await?)
        }
        ThreadCall::DeclineSecret(request) => {
            to(thread.decline_secret(&RequestId(request)).await?)
        }
        ThreadCall::StartMcpSignIn(server) => to(thread.start_mcp_sign_in(&server).await?),
        ThreadCall::FinishMcpSignIn {
            server,
            provider_thread,
            address,
        } => to(thread
            .finish_mcp_sign_in(&server, &provider_thread, &address)
            .await?),
        ThreadCall::SetBranch { branch, worktree } => to(thread
            .set_branch(&branch, worktree.as_deref().map(Path::new))
            .await?),
        ThreadCall::BrowserOpen {
            url,
            viewport,
            look,
        } => to(thread
            .browser_open(url.as_deref(), viewport.as_ref(), &look)
            .await?),
        ThreadCall::BrowserDownload { tab, id } => to(thread.browser_download(&tab, &id).await?),
        ThreadCall::BrowserUpload {
            tab,
            chooser,
            files,
        } => to(thread.browser_upload(&tab, &chooser, &files).await?),
        ThreadCall::PreviewOpen(_)
        | ThreadCall::PreviewWrite { .. }
        | ThreadCall::PreviewClose
        | ThreadCall::BrowserInput { .. } => Err("The service relays previews itself.".to_owned()),
        ThreadCall::ListFiles(directory) => to(thread.list_files(directory.as_deref()).await?),
        ThreadCall::ReadFile(path) => to(thread.read_file(&path).await?),
        ThreadCall::WriteFile { path, contents } => to(thread.write_file(&path, &contents).await?),
        ThreadCall::Terminals => to(thread.terminals().await?),
        ThreadCall::FileShell => to(thread.file_shell().await?),
        ThreadCall::HtmlRenderPage { attachment, title } => {
            to(thread.html_render_page(&attachment, &title).await?)
        }
        ThreadCall::OpenPath {
            path,
            editor,
            reveal,
        } => to(thread.open_path(&path, &editor, reveal).await?),
        ThreadCall::ReadAsset(path) => to(thread.read_asset(&path).await?),
        ThreadCall::ReadAssetPart {
            path,
            offset,
            length,
        } => to(thread.read_asset_part(&path, offset, length).await?),
        ThreadCall::ReadMedia(media) => to(thread.read_media(&media).await?),
        ThreadCall::CancelSetup => to(thread.cancel_setup().await?),
        ThreadCall::RetrySetup(turn) => to(thread.retry_setup(turn).await?),
        ThreadCall::MoveQueued { turn, before } => to(thread.move_queued(turn, before).await?),
        ThreadCall::RecoverFromLimit { resume, snooze } => {
            to(thread.recover_from_limit(resume, snooze).await?)
        }
        ThreadCall::SearchFiles(query) => to(thread.search_files(&query).await?),
        ThreadCall::UsageLimits => to(thread.usage_limits().await?),
        ThreadCall::SourceLimits => to(thread.source_limits().await?),
        ThreadCall::Repositories => to(thread.repositories().await?),
        ThreadCall::ProjectScripts => to(thread.project_scripts().await?),
        ThreadCall::Lineage => to(thread.lineage().await?),
        ThreadCall::MergeBack => to(thread.merge_back().await?),
        ThreadCall::Disconnect => to(thread.disconnect().await?),
        ThreadCall::RestartSession => to(thread.restart_session().await?),
        ThreadCall::LinkedThreadEarlier {
            environment,
            thread: linked,
        } => to(thread.linked_thread_earlier(&environment, &linked)?),
        ThreadCall::LinkedCommandOutput {
            environment,
            thread: linked,
            item,
        } => to(thread
            .linked_command_output(&environment, &linked, item)
            .await?),
        ThreadCall::StopSubagent(id) => to(thread.stop_subagent(&id).await?),
        ThreadCall::Snapshot { .. }
        | ThreadCall::Earlier(_)
        | ThreadCall::Fork { .. }
        | ThreadCall::SideChat(_)
        | ThreadCall::SetTools { .. }
        | ThreadCall::HandoffStart { .. } => Err("The service answers this itself.".to_owned()),
        call => thread.forward(call).await,
    }
}

pub(super) async fn git_call(git: &crate::Git, call: GitCall) -> Result<Value, String> {
    match call {
        GitCall::Status => to(git.status().await?),
        GitCall::Refs {
            query,
            cursor,
            limit,
        } => to(git.refs(&query, cursor, limit).await?),
        GitCall::RemoteBranches {
            query,
            cursor,
            limit,
        } => to(git.remote_branches(&query, cursor, limit).await?),
        GitCall::BranchPullRequests => to(git.branch_pull_requests().await?),
        GitCall::SearchEntries { query, limit } => to(git.search_entries(&query, limit).await?),
        GitCall::Switch(name) => to(git.switch(&name).await?),
        GitCall::CreateBranch(name) => to(git.create_branch(&name).await?),
        GitCall::Init => to(git.init().await?),
        GitCall::Pull => to(git.pull().await?),
        GitCall::DiffFiles {
            source,
            ignore_whitespace,
        } => to(git.diff_files(&source, ignore_whitespace).await?),
        GitCall::FilePatch {
            source,
            file,
            ignore_whitespace,
        } => to(git.file_patch(&source, &file, ignore_whitespace).await?),
        GitCall::BranchCommits(base) => to(git.branch_commits(base.as_deref()).await?),
        GitCall::ResolvePullRequest(reference) => to(git.resolve_pull_request(&reference).await?),
        GitCall::CheckOutPullRequest {
            reference,
            worktree,
        } => to(git.check_out_pull_request(&reference, worktree).await?),
        GitCall::Publish {
            provider,
            repository,
            public,
        } => to(git.publish(&provider, &repository, public).await?),
        GitCall::PullRequests(query) => to(git.pull_requests(&query).await?),
        GitCall::PullRequest(number) => to(git.pull_request(number).await?),
        GitCall::RunPullRequestAction { number, action } => {
            to(git.run_pull_request_action(number, &action).await?)
        }
        GitCall::PullRequestSizes(pulls) => to(git.pull_request_sizes(&pulls).await?),
        GitCall::ForgetPullRequest(number) => to(git.forget_pull_request(number).await?),
        GitCall::UpdatePullRequest { number, edit } => {
            to(git.update_pull_request(number, &edit).await?)
        }
        GitCall::ReactToPullRequest {
            number,
            subject,
            content,
            reacted,
        } => to(git
            .react_to_pull_request(number, subject.as_deref(), &content, reacted)
            .await?),
        GitCall::ReviewerCandidates { number, query } => {
            to(git.reviewer_candidates(number, query.as_deref()).await?)
        }
        GitCall::RequestReviewers {
            number,
            reviewers,
            requested,
        } => to(git.request_reviewers(number, &reviewers, requested).await?),
        GitCall::LabelCandidates(number) => to(git.label_candidates(number).await?),
        GitCall::SetPullRequestLabels {
            number,
            labels,
            applied,
        } => to(git
            .set_pull_request_labels(number, &labels, applied)
            .await?),
        GitCall::PullRequestStack(number) => to(git.pull_request_stack(number).await?),
        GitCall::PullRequestFiles { number, commit } => {
            to(git.pull_request_files(number, commit.as_deref()).await?)
        }
        GitCall::PullRequestActivity(number) => to(git.pull_request_activity(number).await?),
        GitCall::PullRequestArtifacts(at) => to(git.pull_request_artifacts(&at).await?),
        GitCall::PullRequestArtifactHtml {
            at,
            artifact,
            updated,
        } => to(git
            .pull_request_artifact_html(&at, artifact, &updated)
            .await?),
        GitCall::SubmitReview {
            number,
            verdict,
            body,
            comments,
            expected_head_sha,
        } => to(git
            .submit_review(
                number,
                verdict,
                &body,
                comments.as_slice(),
                expected_head_sha.as_deref(),
            )
            .await?),
        GitCall::PullRequestThreads(number) => to(git.pull_request_threads(number).await?),
        GitCall::PullRequestThreadComments {
            number,
            thread,
            cursor,
        } => to(git
            .pull_request_thread_comments(number, &thread, &cursor)
            .await?),
        GitCall::ReplyToThread {
            number,
            thread,
            body,
        } => to(git.reply_to_thread(number, &thread, &body).await?),
        GitCall::ResolveThread {
            number,
            thread,
            resolved,
        } => to(git.resolve_thread(number, &thread, resolved).await?),
        GitCall::UpdateComment {
            number,
            comment,
            body,
        } => to(git.update_comment(number, &comment, &body).await?),
        GitCall::ReviewGuide(number) => to(git.review_guide(number).await?),
        GitCall::GenerateReviewGuide(number) => to(git.generate_review_guide(number).await?),
        GitCall::PullRequestViewed(number) => to(git.pull_request_viewed(number).await?),
        GitCall::SetPullRequestViewed { number, files } => {
            to(git.set_pull_request_viewed(number, files).await?)
        }
        GitCall::CommentOnPullRequest { number, body } => {
            to(git.comment_on_pull_request(number, &body).await?)
        }
        GitCall::PullRequestWorktree(reference) => {
            to(git.pull_request_worktree(&reference).await?)
        }
        GitCall::Issues(query) => to(git.issues(&query).await?),
        GitCall::Issue(reference) => to(git.issue(&reference).await?),
        GitCall::IssueComments { reference, cursor } => {
            to(git.issue_comments(&reference, &cursor).await?)
        }
        GitCall::CommentOnIssue {
            reference,
            body,
            audience,
        } => to(git
            .comment_on_issue(&reference, &body, audience.as_deref())
            .await?),
        GitCall::ReactToIssue {
            reference,
            subject,
            content,
            reacted,
        } => to(git
            .react_to_issue(&reference, subject.as_deref(), &content, reacted)
            .await?),
        GitCall::IssueThreads(reference) => to(git.issue_threads(&reference).await?),
        GitCall::UpdateIssue { reference, edit } => to(git.update_issue(&reference, &edit).await?),
        GitCall::SetIssueState { reference, state } => {
            to(git.set_issue_state(&reference, &state).await?)
        }
        GitCall::IssueCandidates { scope, query } => {
            to(git.issue_candidates(&scope, query.as_deref()).await?)
        }
    }
}
