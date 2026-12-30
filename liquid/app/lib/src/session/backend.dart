import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import '../agent_hosts/host_capabilities.dart';
import '../rust/api/agents.dart';
import '../rust/api/host_settings.dart';
import '../rust/api/linked_thread.dart';
import '../rust/api/attachments.dart';
import '../rust/api/browser.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/command_output.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/file_database.dart';
import '../rust/api/files.dart';
import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/github_accounts.dart';
import '../rust/api/handoff.dart' as handoff;
import '../rust/api/host_notices.dart';
import '../rust/api/hosts.dart';
import '../rust/api/project_settings.dart';
import '../rust/api/provider_setup.dart';
import '../rust/api/replica.dart';
import '../rust/api/routine_requests.dart';
import '../rust/api/scheduled_tasks.dart';
import '../rust/api/session.dart';
import '../rust/api/terminal.dart';
import '../rust/api/thread.dart';
import '../rust/api/thread_tools.dart';
import '../rust/api/tool_approvals.dart';
import '../rust/api/usage.dart';
import '../rust/api/workflows.dart';
import '../rust/third_party/meta_harness_core.dart';
import 'live.dart';
import 'project_handles.dart';

var _lastReading = 0;

const defaultSet = BridgeSetChoice(kind: .defaultSet);
const noSet = BridgeSetChoice(kind: .noSet);
const noToolChanges = BridgeToolChanges(skills: [], servers: []);

typedef HostOpener = Future<HostBackend> Function(String? address);

typedef RepositoryCheckout = ({
  GitBackend git,
  String? address,
  String? environment,
  String root,
});

class HostBackend(AgentHost host) implements HostCapabilities {
  this
    : _live = Live((
        host: host,
        projects: ProjectHandles<AgentProject>(
          open: (root) => host.project(root: root),
          dispose: (project) async => project.dispose(),
        ),
      ), 'This agent host connection has ended.');

  final Live<({AgentHost host, ProjectHandles<AgentProject> projects})> _live;

  AgentHost get _host => _live.use.host;

  ProjectHandles<AgentProject> get _projects => _live.use.projects;

  Future<List<BridgeHostThread>> threads() => _host.threads();

  Future<String> environmentId() => _host.environmentId();

  String? get pairing => _host.pairing();

  Future<BridgeHostAccess> answerTo(LiquidWorkspace workspace, String name) =>
      workspace.answerHost(host: _host, name: name);

  Future<List<String>> expireRoutines(LiquidWorkspace workspace) =>
      workspace.expireSwitchedRoutines(host: _host);

  Future<BridgeRoutineStanding> routineStanding(
    LiquidWorkspace workspace,
    String id,
  ) => workspace.routineRequestStanding(host: _host, id: id);

  Future<BridgeRoutineOutcome> addRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => workspace.addRequestedRoutine(host: _host, id: id);

  Future<BridgeRoutineOutcome> checkRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => workspace.checkRequestedRoutine(host: _host, id: id);

  Future<BridgeRoutineOutcome> declineRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => workspace.declineRequestedRoutine(host: _host, id: id);

  Future<BridgeRoutineOutcome> leaveRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => workspace.leaveRequestedRoutine(host: _host, id: id);

  Future<List<handoff.BridgeHandoffOption>> handoffOptions(
    String root,
    String id,
  ) => _projects.use(
    root,
    (project) async => (await project.open(id: id)).handoffOptions(),
  );

  Future<handoff.BridgeHandoff> handoffStart(
    String root,
    String id, {
    required String environment,
    String? project,
    String? request,
  }) => _projects.use(
    root,
    (host) async => (await host.open(id: id)).handoffStart(
      environmentId: environment,
      projectId: project,
      request: request,
    ),
  );

  Future<void> handoffDecline(String root, String id, String request) =>
      _projects.use(
        root,
        (project) async =>
            (await project.open(id: id)).handoffDecline(request: request),
      );

  Future<void> linkDecline(String root, String id, String request) =>
      _projects.use(
        root,
        (project) async =>
            (await project.open(id: id)).linkDecline(request: request),
      );

  Future<void> handoffCancel(String root, String id) => _projects.use(
    root,
    (project) async => (await project.open(id: id)).handoffCancel(),
  );

  Future<String?> automationTransferHandoff(String thread) =>
      _host.automationTransferHandoff(thread: thread);

  Future<String?> automationTransferJob(String thread, String arrival) =>
      _host.automationTransferJob(thread: thread, handoff: arrival);

  Future<handoff.BridgeAutomationTransferStatus?> automationTransferStatus(
    String thread,
    String job,
  ) => _host.automationTransferStatus(thread: thread, job: job);

  Future<List<handoff.BridgeUnfinishedMove>> unfinishedMoves() =>
      _host.unfinishedMoves();

  Future<void> finishMove(String thread) => _host.finishMove(thread: thread);

  Future<List<handoff.BridgeHostProject>> hostProjects() =>
      _host.hostProjects();
  Future<List<handoff.BridgeHostProject>> gitProjects() => _host.gitProjects();
  Future<handoff.BridgeHostProject> addProject(String root) =>
      _host.addHostProject(root: root);
  Future<handoff.BridgeHostProject> cloneProject(
    String remoteUrl,
    String path,
  ) => _host.cloneHostProject(remoteUrl: remoteUrl, path: path);
  @override
  Future<BridgeGitHubStatus> githubStatus() => _host.githubStatus();
  Future<GitHubRepositoryLookup> lookupGithubRepository(String repository) =>
      _host.lookupGithubRepository(repository: repository);
  Future<ConfigurationChanges> configurationChanges(HostBackend from) async {
    final plan = await _host.configurationChanges(from: from._host);
    return ConfigurationChanges(plan, await plan.changes());
  }

  Future<void> bringConfiguration(
    HostBackend from,
    ConfigurationChanges shown,
  ) => _host.bringConfiguration(from: from._host, shown: shown._plan);

  Future<String> environmentMachine() => _host.environmentMachine();

  Future<void> probe() => _host.probe();

  @override
  Future<BridgeFollows?> capabilitiesFollows() => _host.capabilitiesFollows();

  @override
  Future<void> capabilitiesFollow(BridgeFollows follows) =>
      _host.capabilitiesFollow(follows: follows);

  @override
  Future<BridgeApplyReport> capabilitiesApply(
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlockReport> seen,
    List<BridgeBlock> leave,
  ) => _host.capabilitiesApply(
    follows: follows,
    desired: desired,
    seen: seen,
    leave: leave,
  );

  @override
  Future<BridgeApplyReport> capabilitiesCompare(
    String workspace,
    BridgeCapabilities desired,
  ) => _host.capabilitiesCompare(workspace: workspace, desired: desired);

  @override
  Future<BridgeCapabilities> capabilitiesCurrent() =>
      _host.capabilitiesCurrent();

  @override
  Future<BridgeFollowedSets> capabilitiesSets() => _host.capabilitiesSets();

  @override
  Future<BridgeVersions> capabilitiesVersions() => _host.capabilitiesVersions();

  @override
  Future<List<BridgeServerTools>> capabilitiesServerTools() =>
      _host.capabilitiesServerTools();

  @override
  Future<BridgeServerTools> capabilitiesLookUpTools(String server) =>
      _host.capabilitiesLookUpTools(server: server);

  @override
  Future<void> capabilitiesSetVersionCheck(bool enabled) =>
      _host.capabilitiesSetVersionCheck(enabled: enabled);

  @override
  Future<List<String>> capabilitiesFixVersion(String server) =>
      _host.capabilitiesFixVersion(server: server);

  @override
  Future<Map<String, int>> capabilitiesSetThreads() async => {
    for (final MapEntry(:key, :value)
        in (await _host.capabilitiesSetThreads()).entries)
      key: value.toInt(),
  };

  @override
  Future<BridgeCheck> capabilitiesCheck(
    String file,
    String text, {
    required bool mcpServer,
  }) => _host.capabilitiesCheck(file: file, text: text, mcpServer: mcpServer);

  Future<List<String>> editors() => _host.editors();

  Future<List<BridgeAgent>> agents() => _host.agents();
  Future<BridgeAgent> agentStart(
    String root,
    BridgeModelChoice model,
    BridgePermissions permissions,
    String request, {
    required String thread,
    BridgeSetChoice choice = defaultSet,
  }) => _host.agentStart(
    root: root,
    model: model,
    permissions: permissions,
    request: request,
    thread: thread,
    choice: choice,
  );
  Future<String> agentRemove(String name) => _host.agentRemove(name: name);
  Future<BridgeAgent> agentUpdate(
    String name, {
    String? rename,
    String? icon,
    BridgeModelChoice? model,
    BridgePermissions? permissions,
    BridgeSetChoice? choice,
  }) => _host.agentUpdate(
    name: name,
    rename: rename,
    icon: icon,
    model: model,
    permissions: permissions,
    choice: choice,
  );
  Future<String> agentInstructions(String name) =>
      _host.agentInstructions(name: name);
  Future<void> agentSetInstructions(String name, String text) =>
      _host.agentSetInstructions(name: name, text: text);
  Future<List<BridgeAgentChange>> agentChanges(String name) =>
      _host.agentChanges(name: name);
  Future<void> agentUndo(String name, int change) =>
      _host.agentUndo(name: name, change: change);
  Future<void> agentApply(String name, int change) =>
      _host.agentApply(name: name, change: change);
  Future<void> agentGoOnWithout(String name, String job) =>
      _host.agentGoOnWithout(name: name, job: job);

  Future<List<BridgeArrivedRoutine>> agentArrivedRoutines(
    String name, {
    bool outside = false,
  }) => _host.agentArrivedRoutines(name: name, outside: outside);
  Future<void> agentConfirmRoutines(
    String name,
    List<BridgeArrivedChoice> routines, {
    bool outside = false,
  }) => _host.agentConfirmRoutines(
    name: name,
    routines: routines,
    outside: outside,
  );
  Future<void> agentStartRoutines(
    String name,
    List<BridgeArrivedChoice> routines,
  ) => _host.agentStartRoutines(name: name, routines: routines);
  Future<BridgeAddedRoutine> agentRoutineAdd(
    String name,
    String id,
    String title,
    String prompt,
    BridgeSchedule schedule,
    BridgeDelivery delivery,
  ) => _host.agentRoutineAdd(
    name: name,
    id: id,
    title: title,
    prompt: prompt,
    schedule: schedule,
    delivery: delivery,
  );
  Future<String> agentMention(
    String root,
    String name,
    String thread,
    String text,
  ) => _host.agentMention(name: name, root: root, thread: thread, text: text);
  Future<List<BridgeMention>> agentMentions(String thread) =>
      _host.agentMentions(thread: thread);

  Stream<BridgeEvent> agentAnnouncements() =>
      stopOnCancel(_host.agentAnnouncements(), _host.agentAnnouncementsStop);

  Stream<BridgeEvent> threadChanges() =>
      stopOnCancel(_host.threadChanges(), _host.threadChangesStop);

  Stream<BridgeHostNotices> notices() =>
      stopOnCancel(_host.notices(), _host.noticesStop);

  bool routineChanged(Object error) => taskChanged(error: '$error');

  Stream<BridgeScheduledTasks> scheduledTasks() {
    try {
      final (host, reading) = (_host, ++_lastReading);
      return stopOnCancel(
        host.scheduledTasks(reading: reading),
        () => host.isDisposed
            ? Future.value()
            : host.scheduledTasksStop(reading: reading),
      );
    } on Object catch (error) {
      return Stream.error(error);
    }
  }

  Future<void> runScheduledTask(String id, String createdAt) =>
      _host.runScheduledTask(id: id, createdAt: createdAt);

  Future<void> setScheduledTaskEnabled(
    String id,
    String createdAt, {
    required bool enabled,
  }) => _host.setScheduledTaskEnabled(
    id: id,
    createdAt: createdAt,
    enabled: enabled,
  );

  Future<void> setScheduledTaskDelivery(
    String id,
    String createdAt,
    BridgeDelivery delivery,
  ) => _host.setScheduledTaskDelivery(
    id: id,
    createdAt: createdAt,
    delivery: delivery,
  );

  Future<String?> editScheduledTask(
    String id,
    String createdAt,
    BridgeTaskEdit edit,
  ) => _host.editScheduledTask(id: id, createdAt: createdAt, edit: edit);

  Future<void> deleteScheduledTask(String id, String createdAt) =>
      _host.deleteScheduledTask(id: id, createdAt: createdAt);

  Future<BridgeAddedRoutine> addScheduledTask(BridgeNewTask task) =>
      _host.addScheduledTask(task: task);

  Future<List<TaskProject>> taskProjects() => _host.scheduledTaskProjects();

  Future<String> taskWebhook(String id) => _host.scheduledTaskWebhook(id: id);

  Future<String> renewTaskWebhook(String id) =>
      _host.renewScheduledTaskWebhook(id: id);

  Future<List<WebhookDelivery>> taskDeliveries(String id) =>
      _host.scheduledTaskDeliveries(id: id);

  Future<BridgeWebhookRequest> taskRequest(String id, String delivery) =>
      _host.scheduledTaskRequest(id: id, delivery: delivery);

  Future<void> updateProvider(String instance) =>
      _host.updateProvider(instance: instance);

  Stream<BridgeProviderSetup> providerSetup(String instance) => stopOnCancel(
    _host.providerSetup(instance: instance),
    () => _host.providerSetupStop(instance: instance),
  );

  Future<void> installProvider(String instance) =>
      _host.installProvider(instance: instance);

  Future<void> cancelInstall(String instance, String operation) =>
      _host.cancelInstall(instance: instance, operation: operation);

  Future<void> startSignIn(String instance, String? method) =>
      _host.startSignIn(instance: instance, method: method);

  Future<void> acceptSignIn(String instance, String flow, String step) =>
      _host.acceptSignIn(instance: instance, flow: flow, step: step);

  Future<void> finishSignIn(String instance, BridgeSignInCode code) =>
      _host.finishSignIn(instance: instance, code: code);

  Future<void> cancelSignIn(String instance, String flow) =>
      _host.cancelSignIn(instance: instance, flow: flow);

  Future<void> signOut(String instance) => _host.signOut(instance: instance);

  Future<void> addProvider(BridgeNewProvider provider) =>
      _host.addProvider(provider: provider);

  Future<void> removeProvider(String instance) =>
      _host.removeProvider(instance: instance);

  Future<void> setProviderEnabled(String instance, {required bool enabled}) =>
      _host.setProviderEnabled(instance: instance, enabled: enabled);

  Future<void> addProviderModel(String instance, String model) =>
      _host.addProviderModel(instance: instance, model: model);

  Future<void> removeProviderModel(String instance, String model) =>
      _host.removeProviderModel(instance: instance, model: model);

  Future<void> unusedHomeRead(String instance) =>
      _host.unusedHomeRead(instance: instance);

  Future<ForceStop> forceStop(String thread) => _host.forceStop(thread: thread);

  Future<List<BridgeToolApproval>> toolApprovals() => _host.toolApprovals();

  Future<void> revokeToolApprovals(List<BridgeToolApproval> approvals) =>
      _host.revokeToolApprovals(approvals: approvals);

  Future<List<BridgeGitHubAccountHost>> githubAccounts() =>
      _host.githubAccounts();

  Future<void> setGithubHost(String host, {required bool enabled}) =>
      _host.setGithubHost(host: host, enabled: enabled);

  Future<void> setGithubDefaultAccount(String host, String? account) =>
      _host.setGithubDefaultAccount(host: host, account: account);

  Future<void> setGithubAccountOverride(
    String host,
    BridgeAccountRuleKind kind,
    String name,
    String? account,
  ) => _host.setGithubAccountOverride(
    host: host,
    kind: kind,
    name: name,
    account: account,
  );

  Future<List<BridgeThreadMatch>> searchThreads(String query) =>
      _host.searchThreads(query: query);

  Future<SessionBackend> start(
    String root,
    String text,
    BridgeModelChoice model, {
    required String thread,
    String? title,
    String? base,
    String? branch,
    String? worktree,
    required BridgePermissions permissions,
    bool builtIn = false,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
    List<BridgeThreadReference> threads = const [],
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
    bool passesCalls = false,
  }) async {
    final session = BridgeNewSession(
      thread: thread,
      text: text,
      title: title,
      model: model,
      base: base,
      branch: branch,
      worktree: worktree,
      permissions: permissions,
      outgoing: BridgeOutgoing(
        attachments: attachments,
        reviewComments: reviewComments,
        previewAnnotations: previewAnnotations,
        threads: threads,
      ),
      choice: choice,
      changes: changes,
      passesCalls: passesCalls,
    );
    return SessionBackend._of(
      _live,
      await _projects.use(
        root,
        (project) => builtIn
            ? project.startBuiltIn(session: session)
            : project.start(session: session),
      ),
    );
  }

  Future<BridgeAttachment> uploadAttachment(
    BridgeAttachmentKind kind,
    String name,
    String mimeType,
    Uint8List bytes,
  ) => _host.uploadAttachment(
    kind: kind,
    name: name,
    mimeType: mimeType,
    bytes: bytes,
  );

  Future<void> discardAttachment(String id) => _host.discardAttachment(id: id);
  Future<String?> storePastedKey(String thread, String value) =>
      _host.storePastedKey(thread: thread, value: value);
  Future<SessionBackend> open(String root, String id) async =>
      SessionBackend._of(
        _live,
        await _projects.use(root, (project) => project.open(id: id)),
      );
  Future<bool> onlySessionInWorktree(String root, String id) =>
      _projects.use(root, (project) => project.onlySessionInWorktree(id: id));
  Future<void> delete(String root, String id, {required bool worktree}) =>
      _projects.use(
        root,
        (project) => project.delete(id: id, worktree: worktree),
      );
  Future<bool> deleteUnused(String root, String id) =>
      _projects.use(root, (project) => project.deleteUnused(id: id));
  Future<void> archive(String root, String id, {required bool archived}) =>
      _projects.use(
        root,
        (project) => project.archive(id: id, archived: archived),
      );
  Future<void> rename(String root, String id, {required String title}) =>
      _projects.use(root, (project) => project.rename(id: id, title: title));
  Future<void> reorderThread(
    String root,
    String id, {
    required bool pinned,
    String? before,
    String? after,
  }) => _projects.use(
    root,
    (project) => project.reorderThread(
      id: id,
      pinned: pinned,
      before: before,
      after: after,
    ),
  );
  Future<void> moveThread(String root, String id, String? target) => _projects
      .use(root, (project) => project.moveThread(id: id, root: target));
  Future<void> linkIssue(
    String root,
    String id,
    IssueRef reference, {
    required String url,
    required String displayKey,
    required String title,
  }) => _projects.use(
    root,
    (project) => project.linkIssue(
      id: id,
      reference: reference,
      url: url,
      displayKey: displayKey,
      title: title,
    ),
  );
  Future<void> unlinkIssue(String root, String id, IssueRef reference) =>
      _projects.use(
        root,
        (project) => project.unlinkIssue(id: id, reference: reference),
      );
  Future<void> linkPullRequest(String root, String id, String url) => _projects
      .use(root, (project) => project.linkPullRequest(id: id, url: url));
  Future<void> unlinkPullRequest(String root, String id, PullRequestKey key) =>
      _projects.use(
        root,
        (project) => project.unlinkPullRequest(id: id, key: key),
      );
  Future<void> watchPullRequest(
    String root,
    String id,
    PullRequestKey key, {
    required bool watching,
  }) => _projects.use(
    root,
    (project) => project.watchPullRequest(id: id, key: key, watching: watching),
  );
  Future<void> changeThread(
    String root,
    String id,
    BridgeThreadChange change,
  ) => _projects.use(
    root,
    (project) => project.changeThread(id: id, change: change),
  );
  Future<void> undoThread(
    String root,
    String id,
    BridgeThreadUndo action,
    BridgeThreadPlacement before,
  ) => _projects.use(
    root,
    (project) => project.undoThread(id: id, action: action, before: before),
  );

  Future<void> snoozeThread(String root, String id, {required int untilMs}) =>
      _projects.use(
        root,
        (project) => project.snoozeThread(id: id, untilMs: untilMs),
      );
  GitBackend git(String root) =>
      ._(_projects.use(root, (project) => project.git()), within: _live);
  GitBackend listedGit(String root, {String? remote}) => ._(
    remote == null
        ? _host.git(root: root)
        : _host.listedGit(root: root, remote: remote),
    within: _live,
  );
  Future<List<BridgeProvider>> providers() => _host.providers();
  Future<List<BridgeProviderStatus>> providerStatuses() =>
      _host.providerStatuses();
  Future<void> refreshProvider(String instance) =>
      _host.refreshProvider(instance: instance);
  UsagePeriod usagePeriod(int days) => _host.usagePeriod(days: days);
  Future<BridgeUsageSummary> usage(UsagePeriod period, UsageRead how) =>
      _host.usage(period: period, how: how);
  Future<List<BridgeProviderLimits>> usageLimits({required bool fresh}) =>
      _host.usageLimitsOfHost(fresh: fresh);
  Future<bool> answerUsageAccess(String instance, {required bool allowed}) =>
      _host.answerUsageAccess(instance: instance, allowed: allowed);
  Future<void> changeUsageAccess(String instance, {required bool allowed}) =>
      _host.changeUsageAccess(instance: instance, allowed: allowed);
  Future<ResetCreditUse> useResetCredit(
    String instance,
    String? creditId, {
    String? source,
  }) => _host.useResetCredit(
    instance: instance,
    creditId: creditId,
    source: source,
  );
  Future<List<SavedLimitSource>> limitSources() => _host.limitSources();
  Future<void> addLimitSource({
    required LimitSourceKind kind,
    required String? label,
    required String url,
    required String key,
  }) => _host.addLimitSource(kind: kind, label: label, url: url, key: key);
  Future<void> removeLimitSource(String id) => _host.removeLimitSource(id: id);
  Future<BridgeWorkflowInbox> workflowRuns() => _host.workflowRuns();
  Future<BridgeWorkflowDetail> workflowRun(String runId) =>
      _host.workflowRun(runId: runId);
  Future<void> answerWorkflow(
    String runId,
    String name,
    String choice,
    String? reason,
  ) => _host.answerWorkflow(
    runId: runId,
    name: name,
    choice: choice,
    reason: reason,
  );
  Future<void> resumeWorkflow(String runId) =>
      _host.resumeWorkflow(runId: runId);
  Future<void> cancelWorkflow(String runId) =>
      _host.cancelWorkflow(runId: runId);
  Future<BridgeWorkflowDefinitions> workflowDefinitions() =>
      _host.workflowDefinitions();
  Future<WorkflowWrite> saveWorkflowDefinition(String name, String source) =>
      _host.saveWorkflowDefinition(name: name, source: source);
  Future<WorkflowWrite> deleteWorkflowDefinition(String name) =>
      _host.deleteWorkflowDefinition(name: name);
  Future<BridgeModelChoice?> textGenerationModel() =>
      _host.textGenerationModel();
  Future<void> setTextGenerationModel(BridgeModelChoice model) =>
      _host.setTextGenerationModel(choice: model);
  Future<BridgeModelChoice?> fallbackModel() => _host.fallbackModel();
  Future<void> setFallbackModel(BridgeModelChoice? model) =>
      _host.setFallbackModel(choice: model);
  Future<BridgeModelFallback?> modelFallback(
    BridgeModelChoice wanted,
    String? root,
  ) => _host.modelFallback(wanted: wanted, root: root);
  Future<BridgeModelChoice?> sourceControlWriterModel() =>
      _host.sourceControlWriterModel();
  Future<void> setSourceControlWriterModel(BridgeModelChoice? model) =>
      _host.setSourceControlWriterModel(choice: model);
  Future<BridgeHostSettings> hostSettings() => _host.hostSettings();

  Future<void> updateHostSettings(BridgeHostSettingsPatch patch) =>
      _host.updateHostSettings(patch: patch);

  Future<BridgeProjectSettings> projectSettings(String root) =>
      _host.projectSettings(root: root);
  Future<void> updateProjectSettings(
    String root,
    BridgeProjectSettingsPatch patch,
  ) => _host.updateProjectSettings(root: root, patch: patch);
  Future<List<BridgeModelFavorite>> favorites() => _host.favorites();
  Future<BridgeCatalog> catalog(
    String cwd,
    String instance, {
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
  }) => _host.catalog(
    cwd: cwd,
    instance: instance,
    choice: choice,
    changes: changes,
  );
  Future<void> setFavorites(List<BridgeModelFavorite> favorites) =>
      _host.setFavorites(favorites: favorites);
  Future<String> environmentName() => _host.environmentName();
  void close() {
    if (_live.close() case (:final host, :final projects)?) {
      unawaited(projects.close().whenComplete(host.dispose));
    }
  }
}

class ConfigurationChanges(
  final handoff.BridgeConfigChanges _plan,
  final List<handoff.BridgeConfigChange> changes,
);

class SessionBackend._(final Live<AgentSession> _live, final String id)
    with HeldOpen {
  static Future<SessionBackend> _of(
    Live<Object> host,
    AgentSession session,
  ) async => ._(
    Live(session, 'This thread is no longer open.', within: host),
    await session.id(),
  );

  AgentSession get _session => _live.use;

  Stream<T> _sessionStream<T>(
    Stream<T> Function(AgentSession session) changes,
    Future<void> Function(AgentSession session) stop,
  ) {
    final session = _session;
    return stopOnCancel(
      changes(session),
      () => session.isDisposed ? Future.value() : stop(session),
    );
  }

  Future<BridgeSubscription> subscribe() => _session.subscribe();
  Stream<BridgeEvent> events(int subscription) => _sessionStream(
    (session) => session.events(id: subscription),
    (session) => session.eventsStop(),
  );
  Future<void> confirmApplied(int applied) =>
      _session.confirmApplied(applied: applied);
  Future<BridgeSnapshot> snapshot() => _session.snapshot();
  Future<BridgeEarlierItems> earlier(String cursor) =>
      _session.earlier(cursor: cursor);
  void dropEarlier() => _session.dropEarlier();
  Future<void> send(
    String text, {
    required bool steer,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
    List<BridgeThreadReference> threads = const [],
    bool fresh = false,
    bool compact = false,
    BridgeModelChoice? model,
  }) => _session.send(
    text: text,
    steer: steer,
    outgoing: BridgeOutgoing(
      model: model,
      attachments: attachments,
      reviewComments: reviewComments,
      previewAnnotations: previewAnnotations,
      threads: threads,
    ),
    fresh: fresh,
    compact: compact,
  );
  Future<bool> cancelSetup() => _session.cancelSetup();
  Future<void> retrySetup(int turn) => _session.retrySetup(turn: turn);
  Future<void> stop() => _session.stop();
  Future<List<BridgeTurn>> turns() => _session.turns();
  Future<BridgeTurnDiff> turnDiff(
    int from,
    int to, {
    required bool hideWhitespace,
  }) => _session.turnDiff(from: from, to: to, hideWhitespace: hideWhitespace);
  Future<BridgeFilePatch> turnPatch(
    int from,
    int to,
    String path, {
    required bool hideWhitespace,
  }) => _session.turnPatch(
    from: from,
    to: to,
    path: path,
    hideWhitespace: hideWhitespace,
  );
  Future<String> revert(int turn, {required bool restoreFiles}) =>
      _session.revert(turn: turn, restoreFiles: restoreFiles);
  Future<void> fork(int turn, String thread) =>
      _session.fork(turn: turn, thread: thread);
  Future<void> sideChat(String thread) => _session.sideChat(thread: thread);
  Future<void> respond(String request, String decision) =>
      _session.respond(request: request, decision: decision);
  Future<void> answer(String request, List<BridgeQuestionAnswer> answers) =>
      _session.answer(request: request, answers: answers);
  Future<void> dismiss(String request) => _session.dismiss(request: request);
  Future<void> answerSecret(String request, List<BridgeSecretValue> values) =>
      _session.answerSecret(request: request, values: values);
  Future<void> declineSecret(String request) =>
      _session.declineSecret(request: request);
  Future<BridgeMcpSignInPage> startMcpSignIn(String server) =>
      _session.startMcpSignIn(server: server);
  Future<int> finishMcpSignIn(
    String server,
    String providerThread,
    String address,
  ) => _session.finishMcpSignIn(
    server: server,
    providerThread: providerThread,
    address: address,
  );
  Future<BridgeStatistics> statistics() => _session.statistics();
  Future<BridgeContext?> context() => _session.context();
  Future<BridgeModelChoice?> model() => _session.model();
  Future<BridgePermissions?> permissions() => _session.permissions();
  Future<void> setModel(BridgeModelChoice model) =>
      _session.setModel(model: model);
  Future<void> setTools(
    BridgeSetChoice choice,
    BridgeToolChanges changes,
    List<BridgeToolSwitch> turned,
  ) => _session.setTools(choice: choice, changes: changes, turned: turned);
  Future<void> sendQueuedNow(int turn) => _session.sendQueuedNow(turn: turn);
  Future<void> editQueued(int turn, String text) =>
      _session.editQueued(turn: turn, text: text);
  Future<void> cancelQueued(int turn) => _session.cancelQueued(turn: turn);
  bool outcomeUnknown(Object error) => callUnanswered(error: '$error');
  Future<void> moveQueued(int turn, int? before) =>
      _session.moveQueued(turn: turn, before: before);
  Future<String> title() => _session.title();
  Future<bool> builtIn() => _session.builtIn();
  Future<String?> worktree() => _session.worktree();
  GitBackend git() => ._(_session.git(), within: _live);
  GitBackend repositoryGit(String repository) =>
      ._(_session.repositoryGit(repository: repository), within: _live);
  Future<void> setBranch(String branch, {String? worktree}) =>
      _session.setBranch(branch: branch, worktree: worktree);
  Future<String> exportRecord({required String host, required String day}) =>
      _session.exportRecord(host: host, day: day);
  Future<List<BridgeRepository>> repositories() => _session.repositories();
  Future<List<BridgeProjectScript>> projectScripts() =>
      _session.projectScripts();
  Future<List<BridgeLocalServer>> servers() => _session.serversSubscribe();
  Stream<List<BridgeLocalServer>> serverChanges() => _sessionStream(
    (session) => session.serversEvents(),
    (session) => session.serversStop(),
  );
  Future<void> stopServer(int pid, int port) =>
      _session.stopServer(pid: pid, port: port);
  Future<void> previewOpen(int port) => _session.previewOpen(port: port);
  Future<void> previewClose() => _session.previewClose();
  Future<List<BridgeServerBrowserTab>> browserTabs() =>
      _session.browserTabsSubscribe();
  Stream<List<BridgeServerBrowserTab>> browserTabChanges() => _sessionStream(
    (session) => session.browserTabsEvents(),
    (session) => session.browserTabsStop(),
  );
  Future<BridgeServerBrowserTab> browserOpen({
    String? url,
    BridgeBrowserViewport? viewport,
    String? colorScheme,
    double? zoomFactor,
  }) => _session.browserOpen(
    url: url,
    viewport: viewport,
    colorScheme: colorScheme,
    zoomFactor: zoomFactor,
  );
  Future<void> browserClose(String tab) => _session.browserClose(tab: tab);
  Future<void> browserAdjust(
    String tab, {
    String? colorScheme,
    double? zoomFactor,
    bool hardReload = false,
    String? clear,
  }) => _session.browserAdjust(
    tab: tab,
    colorScheme: colorScheme,
    zoomFactor: zoomFactor,
    hardReload: hardReload,
    clear: clear,
  );
  Future<void> browserResize(String tab, BridgeBrowserViewport viewport) =>
      _session.browserResize(tab: tab, viewport: viewport);
  Stream<BridgeBrowserViewItem> browserView(
    String connection,
    String tab, {
    required int width,
    required int height,
  }) => _sessionStream(
    (session) => session.browserView(
      connection: connection,
      tab: tab,
      width: width,
      height: height,
    ),
    (session) => session.browserViewStop(connection: connection),
  );
  Future<void> browserInput(String connection, Map<String, Object?> message) =>
      _session.browserInput(
        connection: connection,
        message: jsonEncode(message),
      );
  Future<String> browserDownloadSave(String tab, String id, String name) =>
      _session.browserDownloadSave(tab: tab, id: id, name: name);
  Future<void> browserUpload(
    String tab,
    String chooser,
    List<BridgeBrowserUpload> files,
  ) => _session.browserUpload(tab: tab, chooser: chooser, files: files);
  Stream<List<BridgeAutomation>> automations() {
    final reading = ++_lastReading;
    return _sessionStream(
      (session) => session.automations(reading: reading),
      (session) => session.automationsStop(reading: reading),
    );
  }

  Future<void> setAutomationEnabled(
    String id,
    String createdAt, {
    required bool enabled,
  }) => _session.setAutomationEnabled(
    id: id,
    createdAt: createdAt,
    enabled: enabled,
  );
  Future<void> setAutomationDelivery(
    String id,
    String createdAt,
    BridgeDelivery delivery,
  ) => _session.setAutomationDelivery(
    id: id,
    createdAt: createdAt,
    delivery: delivery,
  );
  Future<void> runAutomationNow(String id, String createdAt) =>
      _session.runAutomationNow(id: id, createdAt: createdAt);
  Future<void> visit() => _session.visit();
  Future<BridgeLineage> lineage() => _session.lineageSubscribe();
  Stream<BridgeLineage> lineageChanges() => _sessionStream(
    (session) => session.lineageEvents(),
    (session) => session.lineageStop(),
  );
  Future<void> mergeBack() => _session.mergeBack();
  Future<void> disconnect() => _session.disconnect();
  Future<void> restartSession() => _session.restartSession();
  Future<void> stopSubagent(String id) => _session.stopSubagent(id: id);
  Future<BridgeUsageLimits?> usageLimits() => _session.usageLimits();
  Future<List<BridgeProviderLimits>> sourceLimits() => _session.sourceLimits();
  Future<List<String>> editors() => _session.editors();
  Future<void> openInEditor(String editor) =>
      _session.openInEditor(editor: editor);
  Future<BridgeHostResources> hostResources() => _session.hostResources();

  Future<List<String>> terminals() => _session.terminals();

  static var _views = 0;

  static int newView() => _views++;

  Stream<BridgeCommandOutput> commandOutput(int item) {
    final view = newView();
    return _sessionStream(
      (session) => session.commandOutput(view: view, item: item),
      (session) => session.commandOutputStop(view: view),
    );
  }

  Stream<BridgeLinkedThreadFrame> linkedThread(
    int view,
    String environment,
    String thread, {
    String? through,
  }) => _sessionStream(
    (session) => session.linkedThread(
      view: view,
      environment: environment,
      thread: thread,
      through: through,
    ),
    (session) => session.linkedThreadStop(view: view),
  );

  Future<void> linkedThreadApplied(int view, int applied) =>
      _session.linkedThreadApplied(view: view, applied: applied);

  Future<void> linkedThreadEarlier(String environment, String thread) =>
      _session.linkedThreadEarlier(environment: environment, thread: thread);

  Future<BridgeCommandOutput> linkedCommandOutput(
    String environment,
    String thread,
    int item,
  ) => _session.linkedCommandOutput(
    environment: environment,
    thread: thread,
    item: item,
  );

  Future<void> terminalOpen(
    String terminal, {
    required int cols,
    required int rows,
  }) => _session.terminalOpen(terminal: terminal, cols: cols, rows: rows);
  Stream<BridgeTerminalEvent> terminalEvents(
    String terminal, {
    required int cols,
    required int rows,
  }) => _sessionStream(
    (session) =>
        session.terminalEvents(terminal: terminal, cols: cols, rows: rows),
    (session) => session.terminalStop(terminal: terminal),
  );
  Future<void> terminalWrite(String terminal, String data) =>
      _session.terminalWrite(terminal: terminal, data: data);
  Future<void> terminalResize(
    String terminal, {
    required int cols,
    required int rows,
  }) => _session.terminalResize(terminal: terminal, cols: cols, rows: rows);
  Future<void> terminalClose(String terminal) =>
      _session.terminalClose(terminal: terminal);

  Future<BridgeFileListing> listFiles(String? directory) =>
      _session.filesList(directory: directory);
  Future<BridgeFileContents> readFile(String path) =>
      _session.filesRead(path: path);
  Future<BridgeFileAsset> readAsset(String path) =>
      _session.filesAsset(path: path);
  Future<BridgeFilePart> readAssetPart(String path, int offset, int length) =>
      _session.filesAssetPart(path: path, offset: offset, length: length);
  Future<FileDatabase> openDatabase(String path) =>
      _session.fileDatabase(path: path);
  Future<void> writeFile(String path, String contents) =>
      _session.filesWrite(path: path, contents: contents);
  Future<BridgeFileShell> fileShell() => _session.fileShell();
  Future<void> openPath(String path, String editor, {required bool reveal}) =>
      _session.openPath(path: path, editor: editor, reveal: reveal);
  Future<BridgeContentSearch> searchContents(
    String query, {
    required bool caseSensitive,
    required bool wholeWord,
    required bool regex,
  }) => _session.filesSearch(
    query: query,
    limit: 200,
    caseSensitive: caseSensitive,
    wholeWord: wholeWord,
    regex: regex,
  );
  Future<String> saveFile(String path) => _session.filesSave(path: path);
  Future<String> htmlRenderPage(String attachment, String title) =>
      _session.htmlRenderPage(attachment: attachment, title: title);
  Future<BridgeFileAsset> attachmentMedia(BridgeAttachment file) => _session
      .attachmentMedia(id: file.id, name: file.name, mimeType: file.mimeType);
  Future<String> saveAttachment(BridgeAttachment file) => _session
      .attachmentSave(id: file.id, name: file.name, mimeType: file.mimeType);
  Future<BridgeFileAsset> fileMedia(String path) =>
      _session.fileMedia(path: path);
  Future<String> saveMedia(String path) => _session.fileMediaSave(path: path);
  Future<void> recoverFromLimit({bool? resume, bool? snooze}) =>
      _session.recoverFromLimit(resume: resume, snooze: snooze);

  @override
  void end() => _live.close()?.dispose();
}

class GitBackend._(Future<GitCheckout> git, {Live<Object>? within}) {
  this : _live = Live(git, 'This checkout is no longer open.', within: within);

  GitBackend.unanswered()
    : this._(
        Future<GitCheckout>.error(
          StateError('No agent host answers, so there is no checkout.'),
        )..ignore(),
      );

  final Live<Future<GitCheckout>> _live;

  bool get open => _live.open;

  Future<GitCheckout> get _git => _live.use;

  Future<BridgeGitStatus> status() async => (await _git).status();
  Stream<BridgeGitStatus> watch() {
    final git = _git;
    return stopOnCancel(
      Stream.fromFuture(git).asyncExpand((git) => git.watch()),
      () => git.then((git) => git.watchStop(), onError: (Object _) {}),
    );
  }

  Future<BridgeRefs> refs(
    String query, {
    int cursor = 0,
    int limit = 50,
  }) async => (await _git).refs(query: query, cursor: cursor, limit: limit);

  Future<BridgeRemoteBranches> remoteBranches(
    String query, {
    int cursor = 0,
    int limit = 50,
  }) async =>
      (await _git).remoteBranches(query: query, cursor: cursor, limit: limit);
  Future<List<FileEntry>> searchEntries(String query, int limit) async =>
      (await _git).searchEntries(query: query, limit: limit);
  Future<void> switchTo(String name) async => (await _git).switch_(name: name);
  Future<void> createBranch(String name) async =>
      (await _git).createBranch(name: name);
  Future<void> init() async => (await _git).init();
  Future<(String, String)> pull() async {
    final result = await (await _git).pull();
    return (result.first, result.last);
  }

  Stream<BridgeGitProgress> run(
    GitAction action, {
    String? message,
    List<String>? files,
    bool featureBranch = false,
  }) => Stream.fromFuture(_git).asyncExpand(
    (git) => git.run(
      action: action,
      message: message,
      files: files,
      featureBranch: featureBranch,
    ),
  );
  Future<BridgeDiffFiles> diffFiles(
    BridgeDiffSource source, {
    required bool hideWhitespace,
  }) async =>
      (await _git).diffFiles(source: source, hideWhitespace: hideWhitespace);
  Future<BridgeFilePatch> filePatch(
    BridgeDiffSource source,
    BridgeFileChange file, {
    required bool hideWhitespace,
  }) async => (await _git).filePatch(
    source: source,
    file: file,
    hideWhitespace: hideWhitespace,
  );
  Future<ResolvedPullRequest> resolvePullRequest(String reference) async =>
      (await _git).resolvePullRequest(reference: reference);
  Future<BridgeCheckedOut> checkOutPullRequest(
    String reference, {
    required bool worktree,
  }) async => (await _git).checkOutPullRequest(
    reference: reference,
    worktree: worktree,
  );
  Future<void> publish(
    String provider,
    String repository, {
    required bool public,
  }) async => (await _git).publish(
    provider: provider,
    repository: repository,
    public: public,
  );
  Future<BranchCommits> branchCommits(String? baseRef) async =>
      (await _git).branchCommits(baseRef: baseRef);
  Future<BridgePullRequestDetail> pullRequest(int number) async =>
      (await _git).pullRequest(number: number);
  Future<BridgePullRequestListing> pullRequests(
    BridgePullRequestFilter filter,
  ) async => (await _git).pullRequests(filter: filter);
  Future<BridgeIssueListing> issues(BridgeIssueQuery query) async =>
      (await _git).issues(query: query);
  Future<BridgeIssueDetail> issue(IssueRef reference) async =>
      (await _git).issue(reference: reference);
  Future<BridgeIssueCommentPage> issueComments(
    IssueRef reference,
    String cursor,
  ) async => (await _git).issueComments(reference: reference, cursor: cursor);
  Future<void> commentOnIssue(
    IssueRef reference,
    String body, {
    String? audience,
  }) async => (await _git).commentOnIssue(
    reference: reference,
    body: body,
    audience: audience,
  );
  Future<void> reactToIssue(
    IssueRef reference, {
    String? subject,
    required String content,
    required bool reacted,
  }) async => (await _git).reactToIssue(
    reference: reference,
    subject: subject,
    content: content,
    reacted: reacted,
  );
  Future<List<IssueThread>> issueThreads(IssueRef reference) async =>
      (await _git).issueThreads(reference: reference);
  Future<void> updateIssue(IssueRef reference, IssueEdit edit) async =>
      (await _git).updateIssue(reference: reference, edit: edit);
  Future<void> setIssueState(IssueRef reference, String state) async =>
      (await _git).setIssueState(reference: reference, state: state);
  Future<BridgeIssueCandidates> issueCandidates(
    IssueScope scope, {
    String? query,
  }) async => (await _git).issueCandidates(scope: scope, query: query);
  Future<void> runPullRequestAction(
    int number,
    String action, {
    String? mergeMethod,
    String? updateMethod,
    String? expectedHeadSha,
    BridgeStackHeads? stack,
  }) async => (await _git).runPullRequestAction(
    number: number,
    action: action,
    mergeMethod: mergeMethod,
    updateMethod: updateMethod,
    expectedHeadSha: expectedHeadSha,
    stack: stack,
  );
  Future<BridgePullRequestDiff> pullRequestFiles(
    int number, {
    String? commit,
  }) async => (await _git).pullRequestFiles(number: number, commit: commit);
  Future<void> updatePullRequestComment(
    int number,
    String comment,
    String body,
  ) async => (await _git).updatePullRequestComment(
    number: number,
    comment: comment,
    body: body,
  );
  Future<BridgeReviewGuide> reviewGuide(int number) async =>
      (await _git).reviewGuide(number: number);
  Future<void> generateReviewGuide(int number) async =>
      (await _git).generateReviewGuide(number: number);
  Future<PullRequestActivity> pullRequestActivity(int number) async =>
      (await _git).pullRequestActivity(number: number);
  Future<PullRequestArtifacts> pullRequestArtifacts(ArtifactPage at) async =>
      (await _git).pullRequestArtifacts(at: at);
  Future<BridgeArtifactHtml?> pullRequestArtifactHtml(
    ArtifactPage at,
    int artifact,
    String updated,
  ) async => (await _git).pullRequestArtifactHtml(
    at: at,
    artifact: artifact,
    updated: updated,
  );
  Future<List<LineCount?>> pullRequestSizes(List<PullRequestAt> pulls) async =>
      (await _git).pullRequestSizes(pulls: pulls);
  Future<void> forgetPullRequest(int number) async =>
      (await _git).forgetPullRequest(number: number);
  Future<PullRequestStack?> pullRequestStack(int number) async =>
      (await _git).pullRequestStack(number: number);
  Future<void> updatePullRequest(int number, PullRequestEdit edit) async =>
      (await _git).updatePullRequest(number: number, edit: edit);
  Future<void> reactToPullRequest(
    int number, {
    String? subject,
    required String content,
    required bool reacted,
  }) async => (await _git).reactToPullRequest(
    number: number,
    subject: subject,
    content: content,
    reacted: reacted,
  );
  Future<BridgeReviewerCandidates> reviewerCandidates(
    int number, {
    String? query,
  }) async => (await _git).reviewerCandidates(number: number, query: query);
  Future<void> requestReviewers(
    int number,
    List<BridgeReviewer> reviewers, {
    required bool requested,
  }) async => (await _git).requestReviewers(
    number: number,
    reviewers: reviewers,
    requested: requested,
  );
  Future<BridgeLabelCandidates> labelCandidates(int number) async =>
      (await _git).labelCandidates(number: number);
  Future<void> setPullRequestLabels(
    int number,
    List<String> labels, {
    required bool applied,
  }) async => (await _git).setPullRequestLabels(
    number: number,
    labels: labels,
    applied: applied,
  );
  Future<void> submitPullRequestReview(
    int number,
    ReviewVerdict verdict,
    String body, {
    List<BridgeLineComment> comments = const [],
    String? expectedHeadSha,
  }) async => (await _git).submitPullRequestReview(
    number: number,
    verdict: verdict,
    body: body,
    comments: comments,
    expectedHeadSha: expectedHeadSha,
  );
  Future<List<BridgeReviewThread>> pullRequestThreads(int number) async =>
      (await _git).pullRequestThreads(number: number);
  Future<BridgeThreadPage> pullRequestThreadComments(
    int number,
    String thread,
    String cursor,
  ) async => (await _git).pullRequestThreadComments(
    number: number,
    thread: thread,
    cursor: cursor,
  );
  Future<void> replyToPullRequestThread(
    int number,
    String thread,
    String body,
  ) async => (await _git).replyToPullRequestThread(
    number: number,
    thread: thread,
    body: body,
  );
  Future<void> resolvePullRequestThread(
    int number,
    String thread, {
    required bool resolved,
  }) async => (await _git).resolvePullRequestThread(
    number: number,
    thread: thread,
    resolved: resolved,
  );
  Future<List<BridgeFileViewed>> pullRequestViewed(int number) async =>
      (await _git).pullRequestViewed(number: number);
  Future<void> setPullRequestViewed(
    int number,
    List<BridgeViewedChange> changes,
  ) async =>
      (await _git).setPullRequestViewed(number: number, changes: changes);
  Future<void> commentOnPullRequest(int number, String body) async =>
      (await _git).commentOnPullRequest(number: number, body: body);
  Future<BridgeCheckedOut> pullRequestWorktree(String url) async =>
      (await _git).pullRequestWorktree(url: url);
  void close() => unawaited(
    _live.close()?.then((git) => git.dispose(), onError: (Object _) {}),
  );
}

Stream<T> stopOnCancel<T>(Stream<T> changes, Future<void> Function() stop) {
  late final StreamSubscription<T> subscription;
  var ended = false;
  final controller = StreamController<T>(
    onCancel: () => Future.wait([subscription.cancel(), if (!ended) stop()]),
  );
  subscription = changes.listen(
    controller.add,
    onError: controller.addError,
    onDone: () {
      ended = true;
      unawaited(controller.close());
    },
  );
  return controller.stream;
}
