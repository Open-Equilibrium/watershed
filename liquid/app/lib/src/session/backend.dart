import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import '../rust/api/agents.dart';
import '../rust/api/host_settings.dart';
import '../rust/api/attachments.dart';
import '../rust/api/browser.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/files.dart';
import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/handoff.dart' as handoff;
import '../rust/api/project_settings.dart';
import '../rust/api/session.dart';
import '../rust/api/terminal.dart';
import '../rust/api/thread.dart';
import '../rust/api/thread_tools.dart';
import '../rust/api/usage.dart';
import '../rust/api/workflows.dart';
import 'project_handles.dart';

const defaultSet = BridgeSetChoice(kind: BridgeSetChoiceKind.defaultSet);
const noSet = BridgeSetChoice(kind: BridgeSetChoiceKind.noSet);
const noToolChanges = BridgeToolChanges(skills: [], servers: []);

typedef HostOpener = Future<HostBackend> Function(String? address);

abstract interface class ConfigurationChanges {
  List<handoff.BridgeConfigChange> get changes;
}

abstract interface class HostBackend {
  Future<List<BridgeHostThread>> threads();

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
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
  });
  Future<SessionBackend> open(String root, String id);

  Future<BridgeAttachment> uploadAttachment(
    BridgeAttachmentKind kind,
    String name,
    String mimeType,
    Uint8List bytes,
  );
  Future<void> discardAttachment(String id);

  Future<bool> onlySessionInWorktree(String root, String id);
  Future<void> delete(String root, String id, {required bool worktree});
  Future<void> archive(String root, String id, {required bool archived});
  Future<void> rename(String root, String id, {required String title});
  Future<void> changeThread(String root, String id, BridgeThreadChange change);
  Future<void> snoozeThread(String root, String id, {required int untilMs});
  Future<void> reorderThread(
    String root,
    String id, {
    required bool pinned,
    String? before,
    String? after,
  });
  Future<void> moveThread(String root, String id, String? target);
  Future<void> linkIssue(
    String root,
    String id,
    BridgeIssueRef reference, {
    required String url,
    required String displayKey,
    required String title,
  });
  Future<void> unlinkIssue(String root, String id, BridgeIssueRef reference);

  GitBackend git(String root);
  GitBackend listedGit(String root);
  Future<List<BridgeProvider>> providers();
  Future<List<String>> editors();
  Future<List<BridgeProviderStatus>> providerStatuses();
  Future<BridgeUsageReport> usage(int days);
  Future<List<BridgeProviderLimits>> usageLimits({required bool fresh});
  Future<BridgeWorkflowInbox> workflowRuns();
  Future<BridgeWorkflowDetail> workflowRun(String runId);
  Future<void> answerWorkflow(
    String runId,
    String name,
    String choice,
    String? reason,
  );
  Future<void> resumeWorkflow(String runId);
  Future<void> cancelWorkflow(String runId);
  Future<BridgeWorkflowDefinitions> workflowDefinitions();
  Future<BridgeWorkflowWrite> saveWorkflowDefinition(
    String name,
    String source,
  );
  Future<BridgeWorkflowWrite> deleteWorkflowDefinition(String name);
  Future<BridgeModelChoice?> textGenerationModel();
  Future<void> setTextGenerationModel(BridgeModelChoice model);
  Future<BridgeModelChoice?> sourceControlWriterModel();
  Future<void> setSourceControlWriterModel(BridgeModelChoice? model);
  Future<BridgeHostSettings> hostSettings();
  Future<void> updateHostSettings(BridgeHostSettingsPatch patch);
  Future<BridgeProjectSettings> projectSettings(String root);
  Future<void> updateProjectSettings(
    String root,
    BridgeProjectSettingsPatch patch,
  );
  Future<List<BridgeModelFavorite>> favorites();
  Future<BridgeCatalog> catalog(
    String cwd,
    String instance, {
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
  });
  Future<void> setFavorites(List<BridgeModelFavorite> favorites);

  Future<String> environmentName();

  Future<String> environmentId();

  Future<List<handoff.BridgeHandoffOption>> handoffOptions(
    String root,
    String id,
  );
  Future<handoff.BridgeHandoff> handoffStart(
    String root,
    String id, {
    required String environment,
    String? project,
  });
  Future<void> handoffCancel(String root, String id);

  Future<List<handoff.BridgeHostProject>> hostProjects();
  Future<List<handoff.BridgeHostProject>> gitProjects();
  Future<handoff.BridgeHostProject> addProject(String root);
  Future<handoff.BridgeHostProject> cloneProject(String remoteUrl, String path);
  Future<BridgeGitHubStatus> githubStatus();
  Future<BridgeGitHubRepositoryLookup> lookupGithubRepository(
    String repository,
  );
  Future<ConfigurationChanges> configurationChanges(HostBackend from);
  Future<void> bringConfiguration(HostBackend from, ConfigurationChanges shown);
  Future<String> environmentMachine();

  Future<BridgeFollows?> capabilitiesFollows();
  Future<void> capabilitiesFollow(BridgeFollows follows);
  Future<BridgeApplyReport> capabilitiesApply(
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlock> overwrite,
  );
  Future<BridgeApplyReport> capabilitiesCompare(
    String workspace,
    BridgeCapabilities desired,
  );
  Future<BridgeCapabilities> capabilitiesCurrent();
  Future<BridgeHostSets?> capabilitiesSets();
  Future<BridgeVersions> capabilitiesVersions();
  Future<void> capabilitiesSetVersionCheck(bool enabled);
  Future<List<String>> capabilitiesFixVersion(String server);
  Future<Map<String, int>> capabilitiesSetThreads();
  Future<BridgeCheck> capabilitiesCheck(
    String file,
    String text, {
    required bool mcpServer,
  });

  Future<List<BridgeAgent>> agents();
  Future<BridgeAgent> agentStart(
    String root,
    BridgeModelChoice model,
    BridgePermissions permissions,
    String request, {
    required String thread,
    BridgeSetChoice choice = defaultSet,
  });
  Future<String> agentRemove(String name);
  Future<BridgeAgent> agentUpdate(
    String name, {
    String? rename,
    String? icon,
    BridgeModelChoice? model,
    BridgePermissions? permissions,
    BridgeSetChoice? choice,
  });
  Future<String> agentInstructions(String name);
  Future<void> agentSetInstructions(String name, String text);
  Future<List<BridgeAgentChange>> agentChanges(String name);
  Future<void> agentUndo(String name, int change);
  Future<void> agentApply(String name, int change);
  Future<BridgeAddedRoutine> agentRoutineAdd(
    String name,
    String title,
    String prompt,
    BridgeSchedule schedule,
  );
  Future<String> agentMention(
    String root,
    String name,
    String thread,
    String text,
  );
  Future<List<BridgeMention>> agentMentions(String thread);
  Stream<BridgeEvent> agentAnnouncements();

  void close();
}

abstract interface class SessionBackend {
  String get id;

  Future<BridgeSubscription> subscribe();
  Stream<BridgeEvent> events(int subscription);

  Future<void> confirmApplied(int applied);
  Future<BridgeSnapshot> snapshot();
  Future<void> send(
    String text, {
    required bool steer,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
  });
  Future<void> stop();
  Future<List<BridgeTurn>> turns();

  Future<List<BridgeFileChange>> turnChanges(
    int from,
    int to, {
    required bool hideWhitespace,
  });
  Future<String> turnPatch(
    int from,
    int to,
    String path, {
    required bool hideWhitespace,
  });

  Future<String> revert(int turn, {required bool restoreFiles});

  Future<void> fork(int turn, String thread);
  Future<void> respond(String request, String decision);
  Future<void> answer(String request, List<BridgeQuestionAnswer> answers);
  Future<void> dismiss(String request);
  Future<void> answerSecret(String request, List<BridgeSecretValue> values);
  Future<void> declineSecret(String request);
  Future<BridgeStatistics> statistics();
  Future<BridgeContext?> context();
  Future<BridgeModelChoice?> model();
  Future<BridgePermissions?> permissions();
  Future<void> setModel(BridgeModelChoice model);
  Future<void> setPermissions(BridgePermissions permissions);
  Future<void> setTools(BridgeSetChoice choice, BridgeToolChanges changes);
  Future<void> sendQueuedNow(int turn);
  Future<void> editQueued(int turn, String text);
  Future<void> cancelQueued(int turn);
  Future<String> title();
  Future<bool> builtIn();
  Future<String?> worktree();

  GitBackend git();
  Future<void> setBranch(String branch, {String? worktree});

  Future<String> exportRecord({required String host, required String day});

  Future<List<BridgeLocalServer>> servers();
  Stream<List<BridgeLocalServer>> serverChanges();
  Future<List<BridgeRepository>> repositories();
  Future<List<BridgeProjectScript>> projectScripts();
  Future<void> stopServer(int pid, int port);

  Future<void> previewOpen(int port);
  Future<void> previewClose();

  Future<List<BridgeServerBrowserTab>> browserTabs();
  Stream<List<BridgeServerBrowserTab>> browserTabChanges();
  Future<BridgeServerBrowserTab> browserOpen({
    String? url,
    BridgeBrowserViewport? viewport,
  });
  Future<void> browserClose(String tab);
  Future<void> browserAdjust(
    String tab, {
    String? colorScheme,
    double? zoomFactor,
    bool hardReload = false,
    String? clear,
  });
  Future<void> browserResize(String tab, BridgeBrowserViewport viewport);
  Stream<BridgeBrowserViewItem> browserView(
    String connection,
    String tab, {
    required int width,
    required int height,
  });
  Future<void> browserInput(String connection, Map<String, Object?> message);

  Future<List<BridgeAutomation>> automations();
  Stream<List<BridgeAutomation>> automationChanges();
  Future<void> setAutomationEnabled(String id, {required bool enabled});
  Future<void> runAutomationNow(String id);
  Future<void> visit();

  Future<BridgeLineage> lineage();
  Stream<BridgeLineage> lineageChanges();
  Future<void> mergeBack();
  Future<void> disconnect();
  Future<void> stopSubagent(String id);

  Future<BridgeUsageLimits?> usageLimits();

  Future<List<String>> editors();
  Future<void> openInEditor(String editor);
  Future<BridgeHostResources> hostResources();

  Future<void> terminalOpen(
    String terminal, {
    required int cols,
    required int rows,
  });

  Stream<BridgeTerminalEvent> terminalEvents(
    String terminal, {
    required int cols,
    required int rows,
  });
  Future<void> terminalWrite(String terminal, String data);
  Future<void> terminalResize(
    String terminal, {
    required int cols,
    required int rows,
  });

  Future<void> terminalClose(String terminal);

  Future<BridgeFileListing> listFiles(String? directory);
  Future<BridgeFileContents> readFile(String path);
  Future<BridgeFileAsset> readAsset(String path);
  Future<void> writeFile(String path, String contents);
  Future<BridgeFileShell> fileShell();
  Future<void> openPath(String path, String editor, {required bool reveal});
  Future<BridgeContentSearch> searchContents(
    String query, {
    required bool caseSensitive,
    required bool wholeWord,
    required bool regex,
  });
  Future<String> saveFile(String path);
  Future<String> htmlRenderPage(String attachment, String title);

  void close();
}

typedef RepositoryCheckout = ({GitBackend git, String root});

abstract interface class GitBackend {
  Future<BridgeGitStatus> status();
  Stream<BridgeGitStatus> watch();
  Future<BridgeRefs> refs(String query, {int cursor = 0, int limit = 50});
  Future<BridgeRemoteBranches> remoteBranches(
    String query, {
    int cursor = 0,
    int limit = 50,
  });
  Future<List<BridgePathEntry>> searchEntries(String query, int limit);
  Future<void> switchTo(String name);
  Future<void> createBranch(String name);
  Future<void> init();

  Future<(String, String)> pull();
  Stream<BridgeGitProgress> run(
    BridgeGitAction action, {
    String? message,
    List<String>? files,
    bool featureBranch = false,
  });
  Future<List<BridgeFileChange>> uncommittedChanges({
    required bool hideWhitespace,
  });
  Future<String> uncommittedPatch(String path, {required bool hideWhitespace});
  Future<BridgeResolvedPullRequest> resolvePullRequest(String reference);
  Future<BridgeCheckedOut> checkOutPullRequest(
    String reference, {
    required bool worktree,
  });
  Future<void> publish(
    String provider,
    String repository, {
    required bool public,
  });

  Future<List<BridgeFileChange>> branchChanges({
    required bool hideWhitespace,
    String? baseRef,
  });
  Future<String> branchPatch(
    String path, {
    required bool hideWhitespace,
    String? baseRef,
  });
  Future<BridgePullRequestDetail> pullRequest(int number);
  Future<BridgePullRequestListing> pullRequests(BridgePullRequestFilter filter);
  Future<BridgeIssueListing> issues(BridgeIssueQuery query);
  Future<BridgeIssueDetail> issue(BridgeIssueRef reference);
  Future<BridgeIssueCommentPage> issueComments(
    BridgeIssueRef reference,
    String cursor,
  );
  Future<void> commentOnIssue(
    BridgeIssueRef reference,
    String body, {
    String? audience,
  });
  Future<void> reactToIssue(
    BridgeIssueRef reference, {
    String? subject,
    required String content,
    required bool reacted,
  });
  Future<List<BridgeIssueThread>> issueThreads(BridgeIssueRef reference);
  Future<void> updateIssue(BridgeIssueRef reference, BridgeIssueEdit edit);
  Future<void> setIssueState(BridgeIssueRef reference, String state);
  Future<BridgeIssueCandidates> issueCandidates(
    BridgeIssueScope scope, {
    String? query,
  });
  Future<void> runPullRequestAction(
    int number,
    String action, {
    String? mergeMethod,
    String? updateMethod,
    String? expectedHeadSha,
  });
  Future<BridgePullRequestDiff> pullRequestFiles(int number, {String? commit});
  Future<void> updatePullRequestComment(
    int number,
    String comment,
    String body,
  );
  Future<BridgeReviewGuide> reviewGuide(int number);
  Future<void> generateReviewGuide(int number);
  Future<List<BridgeTimelineEvent>> pullRequestTimeline(int number);
  Future<void> submitPullRequestReview(
    int number,
    BridgeReviewVerdict verdict,
    String body, {
    List<BridgeLineComment> comments = const [],
  });
  Future<List<BridgeReviewThread>> pullRequestThreads(int number);
  Future<BridgeThreadPage> pullRequestThreadComments(
    int number,
    String thread,
    String cursor,
  );
  Future<void> replyToPullRequestThread(int number, String thread, String body);
  Future<void> resolvePullRequestThread(
    int number,
    String thread, {
    required bool resolved,
  });
  Future<List<BridgeFileViewed>> pullRequestViewed(int number);
  Future<void> setPullRequestViewed(
    int number,
    List<BridgeViewedChange> changes,
  );
  Future<void> commentOnPullRequest(int number, String body);

  Future<BridgeCheckedOut> pullRequestWorktree(String url);

  void close();
}

class RustHostBackend implements HostBackend {
  RustHostBackend(AgentHost host)
    : _host = host,
      _projects = ProjectHandles<AgentProject>(
        open: (root) => host.project(root: root),
        dispose: (project) async => project.dispose(),
      );

  final AgentHost _host;
  final ProjectHandles<AgentProject> _projects;

  @override
  Future<List<BridgeHostThread>> threads() => _host.threads();

  @override
  Future<String> environmentId() => _host.environmentId();

  @override
  Future<List<handoff.BridgeHandoffOption>> handoffOptions(
    String root,
    String id,
  ) => _projects.use(
    root,
    (project) async => (await project.open(id: id)).handoffOptions(),
  );

  @override
  Future<handoff.BridgeHandoff> handoffStart(
    String root,
    String id, {
    required String environment,
    String? project,
  }) => _projects.use(
    root,
    (host) async =>
        (await host.open(id: id))
            .handoffStart(environmentId: environment, projectId: project),
  );

  @override
  Future<void> handoffCancel(String root, String id) => _projects.use(
    root,
    (project) async => (await project.open(id: id)).handoffCancel(),
  );

  @override
  Future<List<handoff.BridgeHostProject>> hostProjects() =>
      _host.hostProjects();
  @override
  Future<List<handoff.BridgeHostProject>> gitProjects() => _host.gitProjects();
  @override
  Future<handoff.BridgeHostProject> addProject(String root) =>
      _host.addHostProject(root: root);
  @override
  Future<handoff.BridgeHostProject> cloneProject(
    String remoteUrl,
    String path,
  ) => _host.cloneHostProject(remoteUrl: remoteUrl, path: path);
  @override
  Future<BridgeGitHubStatus> githubStatus() => _host.githubStatus();
  @override
  Future<BridgeGitHubRepositoryLookup> lookupGithubRepository(
    String repository,
  ) => _host.lookupGithubRepository(repository: repository);
  @override
  Future<ConfigurationChanges> configurationChanges(HostBackend from) async {
    final plan = await _host.configurationChanges(
      from: (from as RustHostBackend)._host,
    );
    return _RustConfigurationChanges(plan, await plan.changes());
  }

  @override
  Future<void> bringConfiguration(
    HostBackend from,
    ConfigurationChanges shown,
  ) => _host.bringConfiguration(
    from: (from as RustHostBackend)._host,
    shown: (shown as _RustConfigurationChanges).plan,
  );

  @override
  Future<String> environmentMachine() => _host.environmentMachine();

  @override
  Future<BridgeFollows?> capabilitiesFollows() => _host.capabilitiesFollows();

  @override
  Future<void> capabilitiesFollow(BridgeFollows follows) =>
      _host.capabilitiesFollow(follows: follows);

  @override
  Future<BridgeApplyReport> capabilitiesApply(
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlock> overwrite,
  ) => _host.capabilitiesApply(
    follows: follows,
    desired: desired,
    overwrite: overwrite,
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
  Future<BridgeHostSets?> capabilitiesSets() => _host.capabilitiesSets();

  @override
  Future<BridgeVersions> capabilitiesVersions() => _host.capabilitiesVersions();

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

  @override
  Future<List<String>> editors() => _host.editors();

  @override
  Future<List<BridgeAgent>> agents() => _host.agents();
  @override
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
  @override
  Future<String> agentRemove(String name) => _host.agentRemove(name: name);
  @override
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
  @override
  Future<String> agentInstructions(String name) =>
      _host.agentInstructions(name: name);
  @override
  Future<void> agentSetInstructions(String name, String text) =>
      _host.agentSetInstructions(name: name, text: text);
  @override
  Future<List<BridgeAgentChange>> agentChanges(String name) =>
      _host.agentChanges(name: name);
  @override
  Future<void> agentUndo(String name, int change) =>
      _host.agentUndo(name: name, change: change);
  @override
  Future<void> agentApply(String name, int change) =>
      _host.agentApply(name: name, change: change);
  @override
  Future<BridgeAddedRoutine> agentRoutineAdd(
    String name,
    String title,
    String prompt,
    BridgeSchedule schedule,
  ) => _host.agentRoutineAdd(
    name: name,
    title: title,
    prompt: prompt,
    schedule: schedule,
  );
  @override
  Future<String> agentMention(
    String root,
    String name,
    String thread,
    String text,
  ) => _host.agentMention(name: name, root: root, thread: thread, text: text);
  @override
  Future<List<BridgeMention>> agentMentions(String thread) =>
      _host.agentMentions(thread: thread);

  @override
  Stream<BridgeEvent> agentAnnouncements() =>
      stopOnCancel(_host.agentAnnouncements(), _host.agentAnnouncementsStop);

  @override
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
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
  }) async => RustSessionBackend.of(
    await _projects.use(
      root,
      (project) => builtIn
          ? project.startBuiltIn(
              thread: thread,
              text: text,
              model: model,
              base: base,
              worktree: worktree,
              permissions: permissions,
              attachments: attachments,
              reviewComments: reviewComments,
              previewAnnotations: previewAnnotations,
            )
          : project.start(
              thread: thread,
              text: text,
              title: title,
              model: model,
              base: base,
              branch: branch,
              worktree: worktree,
              permissions: permissions,
              attachments: attachments,
              reviewComments: reviewComments,
              previewAnnotations: previewAnnotations,
              choice: choice,
              changes: changes,
            ),
    ),
  );

  @override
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

  @override
  Future<void> discardAttachment(String id) => _host.discardAttachment(id: id);
  @override
  Future<SessionBackend> open(String root, String id) async =>
      RustSessionBackend.of(
        await _projects.use(root, (project) => project.open(id: id)),
      );
  @override
  Future<bool> onlySessionInWorktree(String root, String id) =>
      _projects.use(root, (project) => project.onlySessionInWorktree(id: id));
  @override
  Future<void> delete(String root, String id, {required bool worktree}) =>
      _projects.use(
        root,
        (project) => project.delete(id: id, worktree: worktree),
      );
  @override
  Future<void> archive(String root, String id, {required bool archived}) =>
      _projects.use(
        root,
        (project) => project.archive(id: id, archived: archived),
      );
  @override
  Future<void> rename(String root, String id, {required String title}) =>
      _projects.use(root, (project) => project.rename(id: id, title: title));
  @override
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
  @override
  Future<void> moveThread(String root, String id, String? target) => _projects
      .use(root, (project) => project.moveThread(id: id, root: target));
  @override
  Future<void> linkIssue(
    String root,
    String id,
    BridgeIssueRef reference, {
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
  @override
  Future<void> unlinkIssue(String root, String id, BridgeIssueRef reference) =>
      _projects.use(
        root,
        (project) => project.unlinkIssue(id: id, reference: reference),
      );
  @override
  Future<void> changeThread(
    String root,
    String id,
    BridgeThreadChange change,
  ) => _projects.use(
    root,
    (project) => project.changeThread(id: id, change: change),
  );
  @override
  Future<void> snoozeThread(String root, String id, {required int untilMs}) =>
      _projects.use(
        root,
        (project) => project.snoozeThread(id: id, untilMs: untilMs),
      );
  @override
  GitBackend git(String root) =>
      RustGitBackend(_projects.use(root, (project) => project.git()));
  @override
  GitBackend listedGit(String root) => RustGitBackend(_host.git(root: root));
  @override
  Future<List<BridgeProvider>> providers() => _host.providers();
  @override
  Future<List<BridgeProviderStatus>> providerStatuses() =>
      _host.providerStatuses();
  @override
  Future<BridgeUsageReport> usage(int days) => _host.usage(days: days);
  @override
  Future<List<BridgeProviderLimits>> usageLimits({required bool fresh}) =>
      _host.usageLimitsOfHost(fresh: fresh);
  @override
  Future<BridgeWorkflowInbox> workflowRuns() => _host.workflowRuns();
  @override
  Future<BridgeWorkflowDetail> workflowRun(String runId) =>
      _host.workflowRun(runId: runId);
  @override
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
  @override
  Future<void> resumeWorkflow(String runId) =>
      _host.resumeWorkflow(runId: runId);
  @override
  Future<void> cancelWorkflow(String runId) =>
      _host.cancelWorkflow(runId: runId);
  @override
  Future<BridgeWorkflowDefinitions> workflowDefinitions() =>
      _host.workflowDefinitions();
  @override
  Future<BridgeWorkflowWrite> saveWorkflowDefinition(
    String name,
    String source,
  ) => _host.saveWorkflowDefinition(name: name, source: source);
  @override
  Future<BridgeWorkflowWrite> deleteWorkflowDefinition(String name) =>
      _host.deleteWorkflowDefinition(name: name);
  @override
  Future<BridgeModelChoice?> textGenerationModel() =>
      _host.textGenerationModel();
  @override
  Future<void> setTextGenerationModel(BridgeModelChoice model) =>
      _host.setTextGenerationModel(choice: model);
  @override
  Future<BridgeModelChoice?> sourceControlWriterModel() =>
      _host.sourceControlWriterModel();
  @override
  Future<void> setSourceControlWriterModel(BridgeModelChoice? model) =>
      _host.setSourceControlWriterModel(choice: model);
  @override
  Future<BridgeHostSettings> hostSettings() => _host.hostSettings();

  @override
  Future<void> updateHostSettings(BridgeHostSettingsPatch patch) =>
      _host.updateHostSettings(patch: patch);

  @override
  Future<BridgeProjectSettings> projectSettings(String root) =>
      _host.projectSettings(root: root);
  @override
  Future<void> updateProjectSettings(
    String root,
    BridgeProjectSettingsPatch patch,
  ) => _host.updateProjectSettings(root: root, patch: patch);
  @override
  Future<List<BridgeModelFavorite>> favorites() => _host.favorites();
  @override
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
  @override
  Future<void> setFavorites(List<BridgeModelFavorite> favorites) =>
      _host.setFavorites(favorites: favorites);
  @override
  Future<String> environmentName() => _host.environmentName();
  @override
  void close() => unawaited(_projects.close().whenComplete(_host.dispose));
}

class _RustConfigurationChanges implements ConfigurationChanges {
  _RustConfigurationChanges(this.plan, this.changes);

  final handoff.BridgeConfigChanges plan;
  @override
  final List<handoff.BridgeConfigChange> changes;
}

class RustSessionBackend implements SessionBackend {
  RustSessionBackend._(this._session, this.id);

  static Future<RustSessionBackend> of(AgentSession session) async =>
      RustSessionBackend._(session, await session.id());

  final AgentSession _session;
  @override
  final String id;

  Stream<T> _sessionStream<T>(
    Stream<T> changes,
    Future<void> Function() stop,
  ) => stopOnCancel(
    changes,
    () => _session.isDisposed ? Future.value() : stop(),
  );

  @override
  Future<BridgeSubscription> subscribe() => _session.subscribe();
  @override
  Stream<BridgeEvent> events(int subscription) =>
      _sessionStream(_session.events(id: subscription), _session.eventsStop);
  @override
  Future<void> confirmApplied(int applied) =>
      _session.confirmApplied(applied: applied);
  @override
  Future<BridgeSnapshot> snapshot() => _session.snapshot();
  @override
  Future<void> send(
    String text, {
    required bool steer,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
  }) => _session.send(
    text: text,
    steer: steer,
    attachments: attachments,
    reviewComments: reviewComments,
    previewAnnotations: previewAnnotations,
  );
  @override
  Future<void> stop() => _session.stop();
  @override
  Future<List<BridgeTurn>> turns() => _session.turns();
  @override
  Future<List<BridgeFileChange>> turnChanges(
    int from,
    int to, {
    required bool hideWhitespace,
  }) =>
      _session.turnChanges(from: from, to: to, hideWhitespace: hideWhitespace);
  @override
  Future<String> turnPatch(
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
  @override
  Future<String> revert(int turn, {required bool restoreFiles}) =>
      _session.revert(turn: turn, restoreFiles: restoreFiles);
  @override
  Future<void> fork(int turn, String thread) =>
      _session.fork(turn: turn, thread: thread);
  @override
  Future<void> respond(String request, String decision) =>
      _session.respond(request: request, decision: decision);
  @override
  Future<void> answer(String request, List<BridgeQuestionAnswer> answers) =>
      _session.answer(request: request, answers: answers);
  @override
  Future<void> dismiss(String request) => _session.dismiss(request: request);
  @override
  Future<void> answerSecret(String request, List<BridgeSecretValue> values) =>
      _session.answerSecret(request: request, values: values);
  @override
  Future<void> declineSecret(String request) =>
      _session.declineSecret(request: request);
  @override
  Future<BridgeStatistics> statistics() => _session.statistics();
  @override
  Future<BridgeContext?> context() => _session.context();
  @override
  Future<BridgeModelChoice?> model() => _session.model();
  @override
  Future<BridgePermissions?> permissions() => _session.permissions();
  @override
  Future<void> setModel(BridgeModelChoice model) =>
      _session.setModel(model: model);
  @override
  Future<void> setPermissions(BridgePermissions permissions) =>
      _session.setPermissions(permissions: permissions);
  @override
  Future<void> setTools(BridgeSetChoice choice, BridgeToolChanges changes) =>
      _session.setTools(choice: choice, changes: changes);
  @override
  Future<void> sendQueuedNow(int turn) => _session.sendQueuedNow(turn: turn);
  @override
  Future<void> editQueued(int turn, String text) =>
      _session.editQueued(turn: turn, text: text);
  @override
  Future<void> cancelQueued(int turn) => _session.cancelQueued(turn: turn);
  @override
  Future<String> title() => _session.title();
  @override
  Future<bool> builtIn() => _session.builtIn();
  @override
  Future<String?> worktree() => _session.worktree();
  @override
  GitBackend git() => RustGitBackend(_session.git());
  @override
  Future<void> setBranch(String branch, {String? worktree}) =>
      _session.setBranch(branch: branch, worktree: worktree);
  @override
  Future<String> exportRecord({required String host, required String day}) =>
      _session.exportRecord(host: host, day: day);
  @override
  Future<List<BridgeRepository>> repositories() => _session.repositories();
  @override
  Future<List<BridgeProjectScript>> projectScripts() =>
      _session.projectScripts();
  @override
  Future<List<BridgeLocalServer>> servers() => _session.serversSubscribe();
  @override
  Stream<List<BridgeLocalServer>> serverChanges() =>
      _sessionStream(_session.serversEvents(), _session.serversStop);
  @override
  Future<void> stopServer(int pid, int port) =>
      _session.stopServer(pid: pid, port: port);
  @override
  Future<void> previewOpen(int port) => _session.previewOpen(port: port);
  @override
  Future<void> previewClose() => _session.previewClose();
  @override
  Future<List<BridgeServerBrowserTab>> browserTabs() =>
      _session.browserTabsSubscribe();
  @override
  Stream<List<BridgeServerBrowserTab>> browserTabChanges() =>
      _sessionStream(_session.browserTabsEvents(), _session.browserTabsStop);
  @override
  Future<BridgeServerBrowserTab> browserOpen({
    String? url,
    BridgeBrowserViewport? viewport,
  }) => _session.browserOpen(url: url, viewport: viewport);
  @override
  Future<void> browserClose(String tab) => _session.browserClose(tab: tab);
  @override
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
  @override
  Future<void> browserResize(String tab, BridgeBrowserViewport viewport) =>
      _session.browserResize(tab: tab, viewport: viewport);
  @override
  Stream<BridgeBrowserViewItem> browserView(
    String connection,
    String tab, {
    required int width,
    required int height,
  }) => _sessionStream(
    _session.browserView(
      connection: connection,
      tab: tab,
      width: width,
      height: height,
    ),
    () => _session.browserViewStop(connection: connection),
  );
  @override
  Future<void> browserInput(String connection, Map<String, Object?> message) =>
      _session.browserInput(
        connection: connection,
        message: jsonEncode(message),
      );
  @override
  Future<List<BridgeAutomation>> automations() =>
      _session.automationsSubscribe();
  @override
  Stream<List<BridgeAutomation>> automationChanges() =>
      _sessionStream(_session.automationsEvents(), _session.automationsStop);
  @override
  Future<void> setAutomationEnabled(String id, {required bool enabled}) =>
      _session.setAutomationEnabled(id: id, enabled: enabled);
  @override
  Future<void> runAutomationNow(String id) => _session.runAutomationNow(id: id);
  @override
  Future<void> visit() => _session.visit();
  @override
  Future<BridgeLineage> lineage() => _session.lineageSubscribe();
  @override
  Stream<BridgeLineage> lineageChanges() =>
      _sessionStream(_session.lineageEvents(), _session.lineageStop);
  @override
  Future<void> mergeBack() => _session.mergeBack();
  @override
  Future<void> disconnect() => _session.disconnect();
  @override
  Future<void> stopSubagent(String id) => _session.stopSubagent(id: id);
  @override
  Future<BridgeUsageLimits?> usageLimits() => _session.usageLimits();
  @override
  Future<List<String>> editors() => _session.editors();
  @override
  Future<void> openInEditor(String editor) =>
      _session.openInEditor(editor: editor);
  @override
  Future<BridgeHostResources> hostResources() => _session.hostResources();

  @override
  Future<void> terminalOpen(
    String terminal, {
    required int cols,
    required int rows,
  }) => _session.terminalOpen(terminal: terminal, cols: cols, rows: rows);
  @override
  Stream<BridgeTerminalEvent> terminalEvents(
    String terminal, {
    required int cols,
    required int rows,
  }) => _sessionStream(
    _session.terminalEvents(terminal: terminal, cols: cols, rows: rows),
    () => _session.terminalStop(terminal: terminal),
  );
  @override
  Future<void> terminalWrite(String terminal, String data) =>
      _session.terminalWrite(terminal: terminal, data: data);
  @override
  Future<void> terminalResize(
    String terminal, {
    required int cols,
    required int rows,
  }) => _session.terminalResize(terminal: terminal, cols: cols, rows: rows);
  @override
  Future<void> terminalClose(String terminal) =>
      _session.terminalClose(terminal: terminal);

  @override
  Future<BridgeFileListing> listFiles(String? directory) =>
      _session.filesList(directory: directory);
  @override
  Future<BridgeFileContents> readFile(String path) =>
      _session.filesRead(path: path);
  @override
  Future<BridgeFileAsset> readAsset(String path) =>
      _session.filesAsset(path: path);
  @override
  Future<void> writeFile(String path, String contents) =>
      _session.filesWrite(path: path, contents: contents);
  @override
  Future<BridgeFileShell> fileShell() => _session.fileShell();
  @override
  Future<void> openPath(String path, String editor, {required bool reveal}) =>
      _session.openPath(path: path, editor: editor, reveal: reveal);
  @override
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
  @override
  Future<String> saveFile(String path) => _session.filesSave(path: path);
  @override
  Future<String> htmlRenderPage(String attachment, String title) =>
      _session.htmlRenderPage(attachment: attachment, title: title);

  @override
  void close() => _session.dispose();
}

class RustGitBackend implements GitBackend {
  RustGitBackend(this._git);

  final Future<GitCheckout> _git;

  @override
  Future<BridgeGitStatus> status() async => (await _git).status();
  @override
  Stream<BridgeGitStatus> watch() => stopOnCancel(
    Stream.fromFuture(_git).asyncExpand((git) => git.watch()),
    () => _git.then((git) => git.watchStop(), onError: (Object _) {}),
  );
  @override
  Future<BridgeRefs> refs(
    String query, {
    int cursor = 0,
    int limit = 50,
  }) async => (await _git).refs(query: query, cursor: cursor, limit: limit);

  @override
  Future<BridgeRemoteBranches> remoteBranches(
    String query, {
    int cursor = 0,
    int limit = 50,
  }) async =>
      (await _git).remoteBranches(query: query, cursor: cursor, limit: limit);
  @override
  Future<List<BridgePathEntry>> searchEntries(String query, int limit) async =>
      (await _git).searchEntries(query: query, limit: limit);
  @override
  Future<void> switchTo(String name) async => (await _git).switch_(name: name);
  @override
  Future<void> createBranch(String name) async =>
      (await _git).createBranch(name: name);
  @override
  Future<void> init() async => (await _git).init();
  @override
  Future<(String, String)> pull() async {
    final result = await (await _git).pull();
    return (result.first, result.last);
  }

  @override
  Stream<BridgeGitProgress> run(
    BridgeGitAction action, {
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
  @override
  Future<List<BridgeFileChange>> uncommittedChanges({
    required bool hideWhitespace,
  }) async => (await _git).uncommittedChanges(hideWhitespace: hideWhitespace);
  @override
  Future<String> uncommittedPatch(
    String path, {
    required bool hideWhitespace,
  }) async =>
      (await _git).uncommittedPatch(path: path, hideWhitespace: hideWhitespace);
  @override
  Future<BridgeResolvedPullRequest> resolvePullRequest(
    String reference,
  ) async => (await _git).resolvePullRequest(reference: reference);
  @override
  Future<BridgeCheckedOut> checkOutPullRequest(
    String reference, {
    required bool worktree,
  }) async => (await _git).checkOutPullRequest(
    reference: reference,
    worktree: worktree,
  );
  @override
  Future<void> publish(
    String provider,
    String repository, {
    required bool public,
  }) async => (await _git).publish(
    provider: provider,
    repository: repository,
    public: public,
  );
  @override
  Future<List<BridgeFileChange>> branchChanges({
    required bool hideWhitespace,
    String? baseRef,
  }) async => (await _git).branchFiles(
    hideWhitespace: hideWhitespace,
    baseRef: baseRef,
  );
  @override
  Future<String> branchPatch(
    String path, {
    required bool hideWhitespace,
    String? baseRef,
  }) async => (await _git).branchPatch(
    path: path,
    hideWhitespace: hideWhitespace,
    baseRef: baseRef,
  );
  @override
  Future<BridgePullRequestDetail> pullRequest(int number) async =>
      (await _git).pullRequest(number: number);
  @override
  Future<BridgePullRequestListing> pullRequests(
    BridgePullRequestFilter filter,
  ) async => (await _git).pullRequests(filter: filter);
  @override
  Future<BridgeIssueListing> issues(BridgeIssueQuery query) async =>
      (await _git).issues(query: query);
  @override
  Future<BridgeIssueDetail> issue(BridgeIssueRef reference) async =>
      (await _git).issue(reference: reference);
  @override
  Future<BridgeIssueCommentPage> issueComments(
    BridgeIssueRef reference,
    String cursor,
  ) async => (await _git).issueComments(reference: reference, cursor: cursor);
  @override
  Future<void> commentOnIssue(
    BridgeIssueRef reference,
    String body, {
    String? audience,
  }) async => (await _git).commentOnIssue(
    reference: reference,
    body: body,
    audience: audience,
  );
  @override
  Future<void> reactToIssue(
    BridgeIssueRef reference, {
    String? subject,
    required String content,
    required bool reacted,
  }) async => (await _git).reactToIssue(
    reference: reference,
    subject: subject,
    content: content,
    reacted: reacted,
  );
  @override
  Future<List<BridgeIssueThread>> issueThreads(
    BridgeIssueRef reference,
  ) async => (await _git).issueThreads(reference: reference);
  @override
  Future<void> updateIssue(
    BridgeIssueRef reference,
    BridgeIssueEdit edit,
  ) async => (await _git).updateIssue(reference: reference, edit: edit);
  @override
  Future<void> setIssueState(BridgeIssueRef reference, String state) async =>
      (await _git).setIssueState(reference: reference, state: state);
  @override
  Future<BridgeIssueCandidates> issueCandidates(
    BridgeIssueScope scope, {
    String? query,
  }) async => (await _git).issueCandidates(scope: scope, query: query);
  @override
  Future<void> runPullRequestAction(
    int number,
    String action, {
    String? mergeMethod,
    String? updateMethod,
    String? expectedHeadSha,
  }) async => (await _git).runPullRequestAction(
    number: number,
    action: action,
    mergeMethod: mergeMethod,
    updateMethod: updateMethod,
    expectedHeadSha: expectedHeadSha,
  );
  @override
  Future<BridgePullRequestDiff> pullRequestFiles(
    int number, {
    String? commit,
  }) async => (await _git).pullRequestFiles(number: number, commit: commit);
  @override
  Future<void> updatePullRequestComment(
    int number,
    String comment,
    String body,
  ) async => (await _git).updatePullRequestComment(
    number: number,
    comment: comment,
    body: body,
  );
  @override
  Future<BridgeReviewGuide> reviewGuide(int number) async =>
      (await _git).reviewGuide(number: number);
  @override
  Future<void> generateReviewGuide(int number) async =>
      (await _git).generateReviewGuide(number: number);
  @override
  Future<List<BridgeTimelineEvent>> pullRequestTimeline(int number) async =>
      (await _git).pullRequestTimeline(number: number);
  @override
  Future<void> submitPullRequestReview(
    int number,
    BridgeReviewVerdict verdict,
    String body, {
    List<BridgeLineComment> comments = const [],
  }) async => (await _git).submitPullRequestReview(
    number: number,
    verdict: verdict,
    body: body,
    comments: comments,
  );
  @override
  Future<List<BridgeReviewThread>> pullRequestThreads(int number) async =>
      (await _git).pullRequestThreads(number: number);
  @override
  Future<BridgeThreadPage> pullRequestThreadComments(
    int number,
    String thread,
    String cursor,
  ) async => (await _git).pullRequestThreadComments(
    number: number,
    thread: thread,
    cursor: cursor,
  );
  @override
  Future<void> replyToPullRequestThread(
    int number,
    String thread,
    String body,
  ) async => (await _git).replyToPullRequestThread(
    number: number,
    thread: thread,
    body: body,
  );
  @override
  Future<void> resolvePullRequestThread(
    int number,
    String thread, {
    required bool resolved,
  }) async => (await _git).resolvePullRequestThread(
    number: number,
    thread: thread,
    resolved: resolved,
  );
  @override
  Future<List<BridgeFileViewed>> pullRequestViewed(int number) async =>
      (await _git).pullRequestViewed(number: number);
  @override
  Future<void> setPullRequestViewed(
    int number,
    List<BridgeViewedChange> changes,
  ) async =>
      (await _git).setPullRequestViewed(number: number, changes: changes);
  @override
  Future<void> commentOnPullRequest(int number, String body) async =>
      (await _git).commentOnPullRequest(number: number, body: body);
  @override
  Future<BridgeCheckedOut> pullRequestWorktree(String url) async =>
      (await _git).pullRequestWorktree(url: url);
  @override
  void close() =>
      unawaited(_git.then((git) => git.dispose(), onError: (Object _) {}));
}

Stream<T> stopOnCancel<T>(Stream<T> changes, Future<void> Function() stop) {
  late final StreamSubscription<T> subscription;
  final controller = StreamController<T>(
    onCancel: () => Future.wait([subscription.cancel(), stop()]),
  );
  subscription = changes.listen(
    controller.add,
    onError: controller.addError,
    onDone: controller.close,
  );
  return controller.stream;
}
