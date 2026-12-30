import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import 'package:intl/intl.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/command_output.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/file_database.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/github_accounts.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/linked_thread.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/project_settings.dart';
import 'package:liquid/src/rust/api/provider_setup.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/routine_requests.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/api/tool_approvals.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/rust/api/workflows.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/live.dart';
import 'package:liquid/src/session/chat_items.dart' show idleActivity;
import 'package:liquid/src/settings/snooze_options.dart';

import 'core_library.dart';
import 'usage_kit.dart';
import 'scheduled_tasks_kit.dart';

const fakeEnvironment = 'env-fake';
const acmeRoot = '/work/acme-api';

String _attached(List<BridgeAttachment> attachments) => attachments.isEmpty
    ? ''
    : ' attachments=${attachments.map((a) => a.id).join(',')}';

class CallLog(final bool Function() _closed) with ListMixin<String> {
  final _calls = <String>[];

  @override
  int get length => _calls.length;

  @override
  set length(int next) => _calls.length = next;

  @override
  String operator [](int index) => _calls[index];

  @override
  void operator []=(int index, String call) => _calls[index] = call;

  @override
  void add(String call) {
    if (_closed()) throw StateError('refused after close: $call');
    _calls.add(call);
  }
}

mixin CallHooks {
  bool get refuses => false;
  late final calls = CallLog(() => refuses);
  final gates = <String, Completer<void>>{};
  final failures = <String, Object>{};

  Future<void> hook(String call) async {
    if (refuses) throw StateError('refused after close: $call');
    await _gated(call);
  }

  final reads = <String, int>{};

  Future<void> _gated(String call) async {
    reads.update(call, (count) => count + 1, ifAbsent: () => 1);
    final gate = gates.remove(call);
    if (gate != null) await gate.future;
    if (failures.remove(call) case final error?) throw error;
  }
}

BridgeHostSettings fakeHostSettings({
  bool worktreeOnDelete = false,
  bool worktreePolicyOverrides = false,
}) => BridgeHostSettings(
  settleOnMerge: true,
  settleAfterDays: 7,
  keepPullRequests: false,
  startFromRemote: true,
  writingMode: .repoConventions,
  customInstructions: '',
  followTemplates: true,
  snoozePresets: defaultSnoozePresets,
  autoResumeLimitedThreads: false,
  snoozeLimitedThreads: false,
  addProjectBaseDirectory: '',
  ghqCloneLayout: false,
  threadTitleInstructions: '',
  worktreesDirectory: '',
  worktreeSubmodules: .inherit,
  branchNamingMode: .static_,
  branchNamePrefix: 't3',
  branchNameInstructions: '',
  worktreeKeepWhen: .uncommittedChanges,
  worktreeAfter: BridgeRetention(enabled: false, days: 0),
  worktreeSettledAfter: BridgeRetention(enabled: false, days: 0),
  worktreeOnDelete: worktreeOnDelete,
  worktreeOnMerge: false,
  worktreeUnchanged: false,
  worktreePolicyOverrides: worktreePolicyOverrides,
  workflows: true,
  mergeMethod: .lastSelected,
  removeAgentCredits: false,
  gitFetchSeconds: 30,
  continueAfterRestarts: true,
  keepAwake: true,
);

String keyFile(int stored) =>
    '/home/me/.t3/userdata/secrets/files/${'$stored'.padLeft(32, '0')}';

class FakeAgentHost({FakeSession? session, FakeGit? git})
    with CallHooks
    implements HostBackend {
  this : session = session ?? FakeSession(), gitBackend = git ?? FakeGit();

  FakeSession session;
  final sessions = <String, FakeSession>{};
  String environment = fakeEnvironment;
  FakeGit gitBackend;
  List<BridgeThreadSummary> threadList = [];
  final openedRoots = <String>[];
  List<BridgeProvider> providerList = [providerOf()];
  List<BridgeProviderStatus> providerStatusList = [];
  BridgeModelChoice? textGeneration;
  BridgeModelChoice? sourceControlWriter;
  BridgeModelChoice? fallback;
  BridgeModelFallback? Function(BridgeModelChoice wanted, String? root)?
  fallbackFor;
  BridgeHostSettings hostSettingsValue = fakeHostSettings();
  Object? hostSettingsError;
  List<BridgeModelFavorite> favoriteList = [];
  BridgeCatalog catalogValue = const BridgeCatalog(commands: [], skills: []);
  final catalogTools = <(BridgeSetChoice, BridgeToolChanges)>[];
  final textGenerationGates = <String, Completer<void>>{};
  bool onlyInWorktree = false;
  Completer<void>? onlyGate;
  Object? openError;
  Completer<void>? hold;
  String root = '/work/acme-api';
  Map<String, String> threadRoots = {};
  final startRoots = <String>[];
  final startThreads = <String>[];
  final callingThreads = <String>[];
  BridgeHostAccess access = .ready;
  void Function()? answered;

  @override
  String? pairing;

  @override
  Future<BridgeHostAccess> answerTo(
    LiquidWorkspace workspace,
    String name,
  ) async {
    await hook('answer');
    answered?.call();
    return access;
  }

  var routineStandingNow = BridgeRoutineStanding.ready;
  final routineOutcomes = <String, BridgeRoutineOutcome>{};
  List<String> expiredRoutines = [];

  Future<BridgeRoutineOutcome> _routine(String call, String id) async {
    calls.add('$call routine');
    final outcome = routineOutcomes[call];
    await hook('$call routine');
    return outcome!;
  }

  @override
  Future<List<String>> expireRoutines(LiquidWorkspace workspace) async {
    await hook('expire routines');
    return expiredRoutines;
  }

  @override
  Future<BridgeRoutineStanding> routineStanding(
    LiquidWorkspace workspace,
    String id,
  ) async {
    await hook('routine standing');
    return routineStandingNow;
  }

  @override
  Future<BridgeRoutineOutcome> addRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => _routine('add', id);

  @override
  Future<BridgeRoutineOutcome> checkRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => _routine('check', id);

  @override
  Future<BridgeRoutineOutcome> declineRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => _routine('decline', id);

  @override
  Future<BridgeRoutineOutcome> leaveRoutine(
    LiquidWorkspace workspace,
    String id,
  ) => _routine('leave', id);

  final startReviewComments = <BridgeReviewComment>[];
  final startPreviewAnnotations = <BridgePreviewAnnotation>[];
  Object? cloneError;
  List<BridgeHostProject> projectList = [];
  List<BridgeHostProject> gitProjectList = [acmeGitProject];
  Object? gitProjectsError;
  final projectSettingsByRoot = <String, BridgeProjectSettings>{};
  List<BridgeHandoffOption> handoffOptionList = [];
  List<BridgeUnfinishedMove> unfinishedMoveList = [];
  String hostName = 'Mac mini';
  bool closed = false;

  @override
  bool get refuses => closed;

  List<BridgeAgent> agentList = [];
  final agentStartThreads = <String>[];
  List<BridgeAgentChange> changeList = [];
  List<BridgeMention> mentionList = [];
  String instructionsText = '';
  String? instructionsError;

  BridgeThreadAgent? _agentOf(String thread) => switch (agentList
      .where((agent) => agent.threads.contains(thread))
      .firstOrNull) {
    final agent? => .new(
      id: agent.id,
      title: agent.title,
      current: agent.thread == thread,
    ),
    null => null,
  };

  @override
  Future<List<BridgeHostThread>> threads() async {
    await hook('threads');
    return [
      for (final thread in threadList)
        BridgeHostThread(
          root: threadRoots[thread.id] ?? root,
          thread: switch (_agentOf(thread.id)) {
            final agent? => copyThread(thread, agent: agent),
            null => thread,
          },
        ),
    ];
  }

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
    List<BridgeThreadReference> threads = const [],
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
    bool passesCalls = false,
  }) async {
    startRoots.add(root);
    startTools.add((choice, changes));
    startThreads.add(thread);
    if (passesCalls) callingThreads.add(thread);
    calls.add(
      'start $text ${model.model} base=$base worktree=$worktree ${permissions.name}${builtIn ? ' built-in' : ''}${_attached(attachments)}${branch == null ? '' : ' branch=$branch'}${title == null ? '' : ' title=$title'}',
    );
    startReviewComments.addAll(reviewComments);
    startPreviewAnnotations.addAll(previewAnnotations);
    startReferences.addAll(threads);
    await hook('start');
    final gate = hold;
    final next = session;
    if (openError case final error?) throw error;
    await gate?.future;
    return next.._openOn(this, thread);
  }

  final startReferences = <BridgeThreadReference>[];
  final startTools = <(BridgeSetChoice, BridgeToolChanges)>[];

  final discarded = <String>[];
  var _uploads = 0;

  @override
  Future<BridgeAttachment> uploadAttachment(
    BridgeAttachmentKind kind,
    String name,
    String mimeType,
    Uint8List bytes,
  ) async {
    calls.add('upload $name ${kind.name} $mimeType ${bytes.length}');
    await hook('upload $name');
    return BridgeAttachment(
      kind: kind,
      id: 'att-${++_uploads}',
      name: name,
      shown: name,
      mimeType: mimeType,
      sizeBytes: bytes.length,
    );
  }

  @override
  Future<void> discardAttachment(String id) async => discarded.add(id);

  final keysStored = <({String thread, String value})>[];
  var storesKeys = true;

  @override
  Future<String?> storePastedKey(String thread, String value) async {
    keysStored.add((thread: thread, value: value));
    await hook('store key');
    return storesKeys ? keyFile(keysStored.length) : null;
  }

  @override
  Future<SessionBackend> open(String root, String id) async {
    calls.add('open $id');
    openedRoots.add(root);
    final gate = hold;
    final next = sessions[id] ?? session;
    if (openError case final error?) throw error;
    await gate?.future;
    return next.._openOn(this, id);
  }

  @override
  Future<bool> onlySessionInWorktree(String root, String id) async {
    await onlyGate?.future;
    return onlyInWorktree;
  }

  @override
  Future<void> delete(String root, String id, {required bool worktree}) async =>
      calls.add('delete $id worktree=$worktree');

  final used = <String>{};

  @override
  Future<bool> deleteUnused(String root, String id) async {
    calls.add('delete unused $id');
    await hook('deleteUnused');
    if (used.contains(id)) return false;
    threadList = [
      for (final listed in threadList)
        if (listed.id != id) listed,
    ];
    return true;
  }

  @override
  Future<String> environmentId() async {
    await hook('environmentId');
    return environment;
  }

  @override
  Future<List<BridgeHostProject>> hostProjects() async {
    await hook('hostProjects');
    return projectList;
  }

  @override
  Future<List<BridgeHostProject>> gitProjects() async {
    await hook('gitProjects');
    if (gitProjectsError case final error?) throw error;
    return gitProjectList;
  }

  @override
  Future<BridgeHostProject> addProject(String root) async {
    await hook('addProject');
    calls.add('add project $root');
    return BridgeHostProject(
      root: root,
      title: root,
      remoteUrl: 'git@github.com:acme/api.git',
    );
  }

  @override
  Future<BridgeHostProject> cloneProject(String remoteUrl, String path) async {
    await hook('cloneProject');
    calls.add('clone $remoteUrl $path');
    if (cloneError case final error?) throw error;
    return BridgeHostProject(root: path, title: path, remoteUrl: remoteUrl);
  }

  BridgeGitHubStatus githubStatusValue = const BridgeGitHubStatus(
    state: .signedIn,
    login: 'akim',
  );
  final lookups = <String, GitHubRepositoryLookup>{};

  @override
  Future<BridgeGitHubStatus> githubStatus() async {
    await hook('githubStatus');
    calls.add('github status');
    return githubStatusValue;
  }

  @override
  Future<GitHubRepositoryLookup> lookupGithubRepository(
    String repository,
  ) async {
    await hook('lookupGithubRepository');
    calls.add('lookup $repository');
    return lookups[repository] ??
        const GitHubRepositoryLookup(
          reason: .notFound,
          detail: 'HTTP 404: Not Found',
        );
  }

  @override
  Future<ConfigurationChanges> configurationChanges(HostBackend from) async =>
      FakeConfigurationChanges();

  @override
  Future<void> bringConfiguration(
    HostBackend from,
    ConfigurationChanges shown,
  ) async {
    calls.add('bring configuration');
  }

  @override
  Future<void> rename(String root, String id, {required String title}) async {
    await hook('rename');
    calls.add('rename $id $title');
  }

  @override
  Future<void> archive(String root, String id, {required bool archived}) async {
    calls.add('archive $id $archived');
    _rebuild(id, archived: archived);
  }

  @override
  Future<void> changeThread(
    String root,
    String id,
    BridgeThreadChange change,
  ) async {
    await hook('changeThread');
    calls.add('${change.name} $id');
    _rebuild(id, change: change);
  }

  @override
  Future<void> undoThread(
    String root,
    String id,
    BridgeThreadUndo action,
    BridgeThreadPlacement before,
  ) async {
    await hook('undoThread');
    calls.add('undo ${action.name} $id');
    threadList = [
      for (final thread in threadList)
        thread.id == id ? copyThread(thread, placement: before) : thread,
    ];
  }

  @override
  Future<void> snoozeThread(
    String root,
    String id, {
    required int untilMs,
  }) async {
    await hook('snoozeThread');
    calls.add('snooze $id $untilMs');
    _rebuild(id, snoozedUntilMs: untilMs);
  }

  void _rebuild(
    String id, {
    bool? archived,
    BridgeThreadChange? change,
    int? snoozedUntilMs,
  }) {
    threadList = [
      for (final thread in threadList)
        if (thread.id != id)
          thread
        else
          copyThread(
            thread,
            archived: archived,
            placement: _placed(thread.placement, change, snoozedUntilMs),
          ),
    ];
  }

  BridgeThreadPlacement _placed(
    BridgeThreadPlacement placement,
    BridgeThreadChange? change,
    int? snoozedUntilMs,
  ) => placementOf(
    pinned: switch (change) {
      .pin => true,
      .unpin => false,
      _ => placement.pinned,
    },
    pinOrderKey: placement.pinOrderKey,
    createdMs: placement.createdMs,
    inboxMs: placement.inboxMs,
    sentMs: placement.sentMs,
    working: placement.working,
    settled: switch (change) {
      .settle => true,
      .unsettle => false,
      _ => placement.settled,
    },
    settledMs: placement.settledMs,
    snoozedUntilMs: change == .unsnooze
        ? null
        : snoozedUntilMs ?? placement.snoozedUntilMs,
    raisedHand: placement.raisedHand,
    completedRun: placement.completedRun,
    activeOrderKey: placement.activeOrderKey,
  );

  @override
  Future<void> reorderThread(
    String root,
    String id, {
    required bool pinned,
    String? before,
    String? after,
  }) async {
    calls.add('reorder $id ${pinned ? 'pinned' : 'active'} $before $after');
  }

  @override
  Future<void> linkIssue(
    String root,
    String id,
    IssueRef reference, {
    required String url,
    required String displayKey,
    required String title,
  }) async {
    await hook('linkIssue');
    calls.add('link $id ${reference.key} $displayKey $title');
  }

  @override
  Future<void> unlinkIssue(String root, String id, IssueRef reference) async {
    await hook('unlinkIssue');
    calls.add('unlink $id ${reference.key}');
  }

  @override
  Future<void> linkPullRequest(String root, String id, String url) async {
    await hook('linkPullRequest');
    calls.add('link $id $url');
  }

  @override
  Future<void> unlinkPullRequest(
    String root,
    String id,
    PullRequestKey key,
  ) async {
    await hook('unlinkPullRequest');
    calls.add('unlink $id ${key.host}/${key.repository}#${key.number}');
  }

  @override
  Future<void> watchPullRequest(
    String root,
    String id,
    PullRequestKey key, {
    required bool watching,
  }) async => calls.add(
    '${watching ? 'watch' : 'unwatch'} $id '
    '${key.host}/${key.repository}#${key.number}',
  );

  @override
  Future<void> moveThread(String root, String id, String? target) async {
    calls.add('move $id $target');
    if (target != null) threadRoots[id] = target;
  }

  final projectGits = <String, FakeGit>{};
  final listedRemotes = <String, String?>{};

  @override
  GitBackend git(String root) =>
      (projectGits[root] ?? gitBackend)._openIn(this);

  @override
  GitBackend listedGit(String root, {String? remote}) {
    listedRemotes[root] = remote;
    return git(root);
  }

  @override
  Future<List<BridgeProvider>> providers() async {
    await hook('providers');
    return providerList;
  }

  @override
  Future<List<BridgeProviderStatus>> providerStatuses() async {
    await hook('providerStatuses');
    return providerStatusList;
  }

  final refreshedProviders = <String>[];

  @override
  Future<void> refreshProvider(String instance) async {
    refreshedProviders.add(instance);
    await hook('refreshProvider');
  }

  BridgeUsageSummary usageSummary = summaryOf();
  BridgeUsageSummary? usageFollowUp;
  ResetCreditUse resetCreditUse = const ResetCreditUse(outcome: 'reset');

  @override
  UsagePeriod usagePeriod(int days) => usagePeriodOf(days);

  final usageAnsweredElsewhere = <String>{};

  @override
  Future<bool> answerUsageAccess(
    String instance, {
    required bool allowed,
  }) async {
    calls.add('access $instance $allowed');
    await hook('answerUsageAccess');
    return !usageAnsweredElsewhere.contains(instance);
  }

  @override
  Future<void> changeUsageAccess(
    String instance, {
    required bool allowed,
  }) async {
    calls.add('change access $instance $allowed');
    await hook('changeUsageAccess');
    providerStatusList = [
      for (final status in providerStatusList)
        status.instance != instance
            ? status
            : BridgeProviderStatus(
                instance: status.instance,
                name: status.name,
                enabled: status.enabled,
                status: status.status,
                headline: status.headline,
                detail: status.detail,
                version: status.version,
                driver: status.driver,
                usageAccess: allowed,
                update: status.update,
                problem: status.problem,
              ),
    ];
  }

  @override
  Future<ResetCreditUse> useResetCredit(
    String instance,
    String? creditId, {
    String? source,
  }) async {
    calls.add(
      'use reset $instance $creditId${source == null ? '' : ' via $source'}',
    );
    await hook('useResetCredit');
    return resetCreditUse;
  }

  final savedLimitSources = <SavedLimitSource>[];

  @override
  Future<List<SavedLimitSource>> limitSources() async {
    await hook('limitSources');
    return [...savedLimitSources];
  }

  @override
  Future<void> addLimitSource({
    required LimitSourceKind kind,
    required String? label,
    required String url,
    required String key,
  }) async {
    calls.add('add source ${kind.name} $label $url $key');
    await hook('addLimitSource');
    savedLimitSources.add(
      SavedLimitSource(
        id: url,
        kind: kind,
        label: label,
        url: url,
        enabled: true,
      ),
    );
  }

  @override
  Future<void> removeLimitSource(String id) async {
    calls.add('remove source $id');
    await hook('removeLimitSource');
    savedLimitSources.removeWhere((source) => source.id == id);
  }

  List<BridgeProviderLimits> limitsList = [];

  @override
  Future<List<BridgeProviderLimits>> usageLimits({required bool fresh}) async {
    calls.add('limits $fresh');
    await hook('usageLimits');
    return limitsList;
  }

  BridgeWorkflowInbox workflowInbox = const BridgeWorkflowInbox(
    runs: [],
    questions: [],
  );
  BridgeWorkflowDetail? workflowDetail;
  BridgeWorkflowDefinitions workflowFiles = const BridgeWorkflowDefinitions(
    directory: '/home/.t3/workflows',
    single: false,
    files: [],
    problems: [],
  );
  WorkflowWrite workflowWrite = const WorkflowWrite(
    changed: true,
    problems: [],
  );
  Object? workflowError;

  @override
  Future<BridgeWorkflowInbox> workflowRuns() async {
    calls.add('workflows');
    await hook('workflows');
    return workflowInbox;
  }

  @override
  Future<BridgeWorkflowDetail> workflowRun(String runId) async {
    calls.add('workflow $runId');
    await hook('workflow');
    return workflowDetail!;
  }

  @override
  Future<void> answerWorkflow(
    String runId,
    String name,
    String choice,
    String? reason,
  ) async {
    calls.add(['answer $runId $name $choice', ?reason].join(' '));
    await hook('answer');
    if (workflowError case final error?) throw error;
  }

  @override
  Future<void> resumeWorkflow(String runId) async {
    calls.add('resume $runId');
    if (workflowError case final error?) throw error;
  }

  @override
  Future<void> cancelWorkflow(String runId) async {
    calls.add('cancel $runId');
    await hook('cancelWorkflow');
    if (workflowError case final error?) throw error;
  }

  @override
  Future<BridgeWorkflowDefinitions> workflowDefinitions() async {
    calls.add('workflow files');
    return workflowFiles;
  }

  @override
  Future<WorkflowWrite> saveWorkflowDefinition(
    String name,
    String source,
  ) async {
    calls.add('save workflow $name');
    if (workflowError case final error?) throw error;
    return workflowWrite;
  }

  @override
  Future<WorkflowWrite> deleteWorkflowDefinition(String name) async {
    calls.add('delete workflow $name');
    if (workflowError case final error?) throw error;
    return workflowWrite;
  }

  @override
  Future<BridgeUsageSummary> usage(UsagePeriod period, UsageRead how) async {
    calls.add('usage ${daysOf(period)} ${how.name}');
    await hook('usage');
    return how == .provisional ? usageSummary : usageFollowUp ?? usageSummary;
  }

  @override
  Future<BridgeModelChoice?> textGenerationModel() async => textGeneration;

  @override
  Future<BridgeHostSettings> hostSettings() async => hostSettingsValue;

  @override
  Future<void> updateHostSettings(BridgeHostSettingsPatch patch) async {
    calls.add('host settings');
    await hook('updateHostSettings');
    if (hostSettingsError case final error?) throw error;
    hostSettingsValue = patchedHostSettings(
      settings: hostSettingsValue,
      patch: patch,
    );
  }

  BridgeProjectSettings projectSettingsOf(String root) =>
      projectSettingsByRoot[root] ??
      const BridgeProjectSettings(
        actions: [],
        autoPull: false,
        file: BridgeProjectFile(status: .missing, actions: []),
      );

  @override
  Future<BridgeProjectSettings> projectSettings(String root) async =>
      projectSettingsOf(root);

  @override
  Future<void> updateProjectSettings(
    String root,
    BridgeProjectSettingsPatch patch,
  ) async {
    calls.add('project settings $root');
    final current = projectSettingsOf(root);
    projectSettingsByRoot[root] = BridgeProjectSettings(
      actions: patch.actions ?? current.actions,
      autoPull: patch.autoPull ?? current.autoPull,
      file: current.file,
    );
  }

  @override
  Future<List<BridgeModelFavorite>> favorites() async {
    await hook('favorites');
    return favoriteList;
  }

  @override
  Future<BridgeCatalog> catalog(
    String cwd,
    String instance, {
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
  }) async {
    catalogTools.add((choice, changes));
    return catalogValue;
  }

  @override
  Future<void> setFavorites(List<BridgeModelFavorite> favorites) async {
    calls.add('favorites ${favorites.map((f) => f.model).join(',')}');
    favoriteList = favorites;
  }

  @override
  Future<void> setTextGenerationModel(BridgeModelChoice model) async {
    calls.add('text generation ${model.model}');
    await textGenerationGates[model.model]?.future;
    textGeneration = model;
  }

  @override
  Future<BridgeModelChoice?> fallbackModel() async {
    await hook('fallbackModel');
    return fallback;
  }

  @override
  Future<void> setFallbackModel(BridgeModelChoice? model) async {
    await hook('setFallbackModel');
    fallback = model;
  }

  @override
  Future<BridgeModelFallback?> modelFallback(
    BridgeModelChoice wanted,
    String? root,
  ) async {
    await hook('modelFallback');
    return fallbackFor?.call(wanted, root);
  }

  @override
  Future<BridgeModelChoice?> sourceControlWriterModel() async =>
      sourceControlWriter;

  @override
  Future<void> setSourceControlWriterModel(BridgeModelChoice? model) async {
    calls.add('source control writer ${model?.model ?? 'off'}');
    sourceControlWriter = model;
  }

  @override
  Future<String> environmentName() async {
    await hook('environmentName');
    return hostName;
  }

  @override
  void close() => closed = true;

  final announcements = StreamController<BridgeEvent>.broadcast(sync: true);

  @override
  Stream<BridgeEvent> agentAnnouncements() => announcements.stream;

  void announceAgentChange() => announcements.add(event(.agentChanged, 0));

  final threadNews = StreamController<BridgeEvent>.broadcast(sync: true);

  @override
  Stream<BridgeEvent> threadChanges() => threadNews.stream;

  final noticeNews = StreamController<BridgeHostNotices>.broadcast(sync: true);

  @override
  Stream<BridgeHostNotices> notices() => noticeNews.stream;

  List<BridgeScheduledTask>? scheduledTaskList;
  final taskNews = StreamController<List<BridgeScheduledTask>>.broadcast(
    sync: true,
  );

  List<BridgeMissingRoutines> mayMiss = const [];

  BridgeScheduledTasks _listed(List<BridgeScheduledTask> tasks) =>
      BridgeScheduledTasks(tasks: tasks, mayMiss: mayMiss);

  static const changed = 'The routine is another one now.';

  @override
  bool routineChanged(Object error) => '$error' == changed;

  @override
  Stream<BridgeScheduledTasks> scheduledTasks() async* {
    await hook('scheduledTasks');
    yield _listed(
      scheduledTaskList ??
          [
            for (final task in session.automationList)
              BridgeScheduledTask(
                automation: task,
                prompt: '',
                setup: setupOf(.fullAccess),
              ),
          ],
    );
    yield* taskNews.stream.map(_listed);
  }

  @override
  Future<void> runScheduledTask(String id, String createdAt) async {
    calls.add('run $id $createdAt');
    await hook('runScheduledTask');
  }

  @override
  Future<void> setScheduledTaskEnabled(
    String id,
    String createdAt, {
    required bool enabled,
  }) async {
    calls.add('${enabled ? 'resume' : 'pause'} $id $createdAt');
    await hook('setScheduledTaskEnabled');
  }

  @override
  Future<void> setScheduledTaskDelivery(
    String id,
    String createdAt,
    BridgeDelivery delivery,
  ) async {
    calls.add('deliver $id $createdAt ${delivery.name}');
    await hook('setScheduledTaskDelivery');
  }

  @override
  Future<String?> editScheduledTask(
    String id,
    String createdAt,
    BridgeTaskEdit edit,
  ) async {
    calls.add('edit $id $createdAt');
    taskEdits.add(edit);
    await hook('editScheduledTask');
    return edit.schedule?.kind == .webhook
        ? 'http://127.0.0.1:3773/api/hooks/$id/secret'
        : null;
  }

  final taskEdits = <BridgeTaskEdit>[];

  final taskIds = <String>[];
  final newTasks = <BridgeNewTask>[];

  @override
  Future<BridgeAddedRoutine> addScheduledTask(BridgeNewTask task) async {
    final schedule = task.schedule;
    calls.add('add ${task.title} ${schedule.kind.name} ${task.delivery.name}');
    taskIds.add(task.id);
    newTasks.add(task);
    await hook('addScheduledTask');
    return BridgeAddedRoutine(
      id: 'task-8',
      webhook: schedule.kind == .webhook ? await taskWebhook('task-8') : null,
    );
  }

  List<TaskProject> taskProjectList = [];

  @override
  Future<List<TaskProject>> taskProjects() async {
    await hook('taskProjects');
    return taskProjectList;
  }

  var _rotated = 0;

  @override
  Future<String> taskWebhook(String id) async =>
      'http://mini.example:3773/api/hooks/$id/token-$_rotated';

  @override
  Future<String> renewTaskWebhook(String id) async {
    calls.add('rotate $id');
    _rotated++;
    await hook('renewTaskWebhook');
    return taskWebhook(id);
  }

  List<BridgeWebhookRequest> requestList = [];

  @override
  Future<List<WebhookDelivery>> taskDeliveries(String id) async {
    await hook('taskDeliveries');
    return [for (final request in requestList) request.delivery];
  }

  @override
  Future<BridgeWebhookRequest> taskRequest(String id, String delivery) async =>
      requestList.firstWhere((request) => request.delivery.id == delivery);

  @override
  Future<void> deleteScheduledTask(String id, String createdAt) async {
    calls.add('delete $id $createdAt');
    await hook('deleteScheduledTask');
  }

  @override
  Future<void> updateProvider(String instance) async {
    calls.add('update provider $instance');
    await hook('updateProvider');
  }

  final _setups = <String, BridgeProviderSetup>{};
  final _setupNews = StreamController<String>.broadcast(sync: true);

  void setUpNow(String instance, BridgeProviderSetup setup) {
    _setups[instance] = setup;
    _setupNews.add(instance);
  }

  @override
  Stream<BridgeProviderSetup> providerSetup(String instance) async* {
    calls.add('follow setup $instance');
    await hook('providerSetup');
    if (_setups[instance] case final setup?) yield setup;
    yield* _setupNews.stream
        .where((changed) => changed == instance)
        .map((_) => _setups[instance]!);
  }

  Future<void> _asked(String name, String call) async {
    calls.add(call);
    await hook(name);
  }

  @override
  Future<void> installProvider(String instance) =>
      _asked('installProvider', 'install $instance');

  @override
  Future<void> cancelInstall(String instance, String operation) =>
      _asked('cancelInstall', 'cancel install $instance $operation');

  @override
  Future<void> startSignIn(String instance, String? method) => _asked(
    'startSignIn',
    'sign in $instance${method == null ? '' : ' $method'}',
  );

  @override
  Future<void> acceptSignIn(String instance, String flow, String step) =>
      _asked('acceptSignIn', 'accept sign-in $instance $flow $step');

  @override
  Future<void> finishSignIn(String instance, BridgeSignInCode code) => _asked(
    'finishSignIn',
    'finish sign-in $instance ${code.flow} ${code.step} ${code.asked.name} '
        '${code.pasted}',
  );

  @override
  Future<void> cancelSignIn(String instance, String flow) =>
      _asked('cancelSignIn', 'cancel sign-in $instance $flow');

  @override
  Future<void> signOut(String instance) =>
      _asked('signOut', 'sign out $instance');

  final addedProviders = <BridgeNewProvider>[];

  @override
  Future<void> addProvider(BridgeNewProvider provider) async {
    await hook('addProvider');
    addedProviders.add(provider);
  }

  @override
  Future<void> removeProvider(String instance) =>
      _asked('removeProvider', 'remove provider $instance');

  @override
  Future<void> setProviderEnabled(String instance, {required bool enabled}) =>
      _asked(
        'setProviderEnabled',
        '${enabled ? 'enable' : 'disable'} provider $instance',
      );

  @override
  Future<void> addProviderModel(String instance, String model) =>
      _asked('addProviderModel', 'add model $instance $model');

  @override
  Future<void> removeProviderModel(String instance, String model) =>
      _asked('removeProviderModel', 'remove model $instance $model');

  @override
  Future<void> unusedHomeRead(String instance) =>
      _asked('unusedHomeRead', 'read unused home $instance');

  ForceStop forceStopped = const ForceStop(end: .stopped, sharedWith: 0);

  @override
  Future<ForceStop> forceStop(String thread) async {
    calls.add('force stop $thread');
    await hook('forceStop');
    return forceStopped;
  }

  List<BridgeToolApproval> toolApprovalList = [];

  @override
  Future<List<BridgeToolApproval>> toolApprovals() async {
    await hook('toolApprovals');
    return [...toolApprovalList];
  }

  @override
  Future<void> revokeToolApprovals(List<BridgeToolApproval> approvals) async {
    calls.add('revoke ${approvals.map((one) => one.tool).join(', ')}');
    await hook('revokeToolApprovals');
    toolApprovalList = [
      for (final one in toolApprovalList)
        if (!approvals.contains(one)) one,
    ];
  }

  List<BridgeGitHubAccountHost> accountHosts = [];

  @override
  Future<List<BridgeGitHubAccountHost>> githubAccounts() async {
    await hook('githubAccounts');
    return accountHosts;
  }

  @override
  Future<void> setGithubHost(String host, {required bool enabled}) async {
    calls.add('github account $host ${enabled ? 'on' : 'off'}');
    await hook('setGithubAccount');
  }

  @override
  Future<void> setGithubDefaultAccount(String host, String? account) async {
    calls.add('github account $host $account');
    await hook('setGithubAccount');
  }

  @override
  Future<void> setGithubAccountOverride(
    String host,
    BridgeAccountRuleKind kind,
    String name,
    String? account,
  ) async {
    calls.add('github account $host ${kind.name} $name $account');
    await hook('setGithubAccount');
  }

  void announceThreads(List<BridgeThreadSummary> threads) {
    threadList = threads;
    threadNews.add(event(.threadsChanged, 0));
  }

  Map<String, List<BridgeThreadMatch>> matches = {};

  @override
  Future<List<BridgeThreadMatch>> searchThreads(String query) async {
    await hook('searchThreads');
    calls.add('search $query');
    return matches[query] ?? const [];
  }

  @override
  Future<String> environmentMachine() async => 'server';

  @override
  Future<void> probe() async => calls.add('probe');

  BridgeFollows? follows;

  @override
  Future<BridgeFollows?> capabilitiesFollows() async => follows;

  @override
  Future<void> capabilitiesFollow(BridgeFollows follows) async {
    calls.add('follow ${follows.workspace}');
    this.follows = follows;
  }

  @override
  Future<BridgeApplyReport> capabilitiesApply(
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlockReport> seen,
    List<BridgeBlock> leave,
  ) async => _applied;

  @override
  Future<BridgeApplyReport> capabilitiesCompare(
    String workspace,
    BridgeCapabilities desired,
  ) async => _applied;

  @override
  Future<BridgeCapabilities> capabilitiesCurrent() async =>
      const BridgeCapabilities(instructions: [], skills: [], mcpServers: []);

  BridgeHostSets? hostSets;
  BridgeVersions versions = const BridgeVersions(check: true, servers: []);

  @override
  Future<BridgeFollowedSets> capabilitiesSets() async =>
      BridgeFollowedSets(workspace: follows?.workspace, sets: hostSets);

  @override
  Future<List<BridgeServerTools>> capabilitiesServerTools() async => const [];

  @override
  Future<BridgeServerTools> capabilitiesLookUpTools(String server) =>
      throw UnimplementedError();

  @override
  Future<BridgeVersions> capabilitiesVersions() async => versions;

  @override
  Future<void> capabilitiesSetVersionCheck(bool on) async {
    calls.add('version check $on');
    versions = BridgeVersions(check: on, servers: versions.servers);
  }

  @override
  Future<List<String>> capabilitiesFixVersion(String server) async => const [];

  @override
  Future<Map<String, int>> capabilitiesSetThreads() async => const {};

  @override
  Future<BridgeCheck> capabilitiesCheck(
    String file,
    String text, {
    required bool mcpServer,
  }) async => const BridgeCheck(checked: true, diagnostics: []);

  List<String> hostEditors = ['vscode'];

  @override
  Future<List<String>> editors() async => hostEditors;

  @override
  Future<List<BridgeAgent>> agents() async {
    await hook('agents');
    return agentList;
  }

  @override
  Future<BridgeAgent> agentStart(
    String root,
    BridgeModelChoice model,
    BridgePermissions permissions,
    String request, {
    required String thread,
    BridgeSetChoice choice = defaultSet,
  }) async {
    agentStartThreads.add(thread);
    await hook('agentStart');
    calls.add('agent start $request');
    final started = agentOf('agent-1', named: false, thread: thread);
    agentList = [...agentList, started];
    return started;
  }

  @override
  Future<List<BridgeUnfinishedMove>> unfinishedMoves() async {
    await hook('unfinishedMoves');
    return unfinishedMoveList;
  }

  String? lastArrival;
  final jobs = <(String, String), String>{};
  final transfers = <(String, String), BridgeAutomationTransferStatus>{};

  @override
  Future<String?> automationTransferHandoff(String thread) async {
    final arrival = lastArrival;
    await hook('transferHandoff');
    return arrival;
  }

  @override
  Future<String?> automationTransferJob(String thread, String arrival) async {
    final job = jobs[(thread, arrival)];
    await hook('transferJob $arrival');
    return job;
  }

  @override
  Future<BridgeAutomationTransferStatus?> automationTransferStatus(
    String thread,
    String job,
  ) async {
    final status = transfers[(thread, job)];
    await hook('transferStatus $job');
    return status;
  }

  @override
  Future<void> finishMove(String thread) async {
    calls.add('finish move $thread');
    await hook('finishMove');
  }

  @override
  Future<List<BridgeHandoffOption>> handoffOptions(
    String root,
    String id,
  ) async {
    await hook('handoffOptions');
    calls.add('handoff options $id');
    return handoffOptionList;
  }

  @override
  Future<BridgeHandoff> handoffStart(
    String root,
    String id, {
    required String environment,
    String? project,
    String? request,
  }) async {
    await hook('handoffStart');
    calls.add(
      [
        'handoff start $id $environment ${project ?? 'null'}',
        ?request,
      ].join(' '),
    );
    final option = handoffOptionList.firstWhere(
      (option) => option.environmentId == environment,
    );
    final answer = BridgeHandoff(
      state: .departing,
      handoffId: 'handoff-1',
      environmentId: environment,
      label: option.label,
      projectId: project,
      acceptedAt: null,
      threadId: null,
      lastError: null,
    );
    session.handoff = answer;
    return answer;
  }

  @override
  Future<void> handoffDecline(String root, String id, String request) async {
    await hook('handoffDecline');
    calls.add('handoff decline $id $request');
  }

  @override
  Future<void> linkDecline(String root, String id, String request) async {
    calls.add('link decline $id $request');
    await hook('linkDecline');
  }

  @override
  Future<void> handoffCancel(String root, String id) async {
    calls.add('handoff cancel $id');
    session.handoff = null;
  }

  @override
  Future<String> agentRemove(String id) async {
    calls.add('agent remove $id');
    final agent = agentList.firstWhere((agent) => agent.id == id);
    agentList = [
      for (final other in agentList)
        if (other.id != id) other,
    ];
    return '/home/agents/${agent.name}/memory';
  }

  @override
  Future<BridgeAgent> agentUpdate(
    String id, {
    String? rename,
    String? icon,
    BridgeModelChoice? model,
    BridgePermissions? permissions,
    BridgeSetChoice? choice,
  }) async {
    calls.add(
      'agent update $id rename=$rename${icon == null ? '' : ' icon=$icon'} '
      'model=${model?.model} permissions=${permissions?.name}'
      '${choice == null ? '' : ' set=${choice.id ?? choice.kind.name}'}',
    );
    final agent = agentList.firstWhere((agent) => agent.id == id);
    final next = BridgeAgent(
      id: agent.id,
      name: agent.name,
      title: rename ?? agent.title,
      icon: icon ?? agent.icon,
      named: agent.named,
      root: agent.root,
      model: model ?? agent.model,
      permissions: permissions ?? agent.permissions,
      memory: agent.memory,
      thread: agent.thread,
      threads: agent.threads,
      nextRunMs: agent.nextRunMs,
      setId: choice == null ? agent.setId : choice.id,
    );
    agentList = [for (final other in agentList) other.id == id ? next : other];
    return next;
  }

  @override
  Future<String> agentInstructions(String name) async =>
      instructionsError == null ? instructionsText : throw instructionsError!;

  @override
  Future<void> agentSetInstructions(String name, String text) async {
    calls.add('agent instructions $name');
    instructionsText = text;
  }

  @override
  Future<List<BridgeAgentChange>> agentChanges(String name) async => changeList;

  @override
  Future<void> agentUndo(String name, int change) async {
    await hook('agentUndo');
    calls.add('agent undo $name $change');
  }

  @override
  Future<void> agentApply(String name, int change) async =>
      calls.add('agent apply $name $change');

  @override
  Future<void> agentGoOnWithout(String name, String job) async {
    calls.add('go on without $name $job');
    await hook('agentGoOnWithout');
  }

  List<BridgeArrivedRoutine> arrivedList = [];
  List<BridgeArrivedRoutine> outsideList = [];
  void Function()? onManaged;

  String _chosen(List<BridgeArrivedChoice> routines) => [
    for (final BridgeArrivedChoice(:id, :createdAt, :version) in routines)
      '$id|$createdAt|$version',
  ].join(', ');

  @override
  Future<List<BridgeArrivedRoutine>> agentArrivedRoutines(
    String name, {
    bool outside = false,
  }) async {
    await hook('agentArrivedRoutines');
    return outside ? outsideList : arrivedList;
  }

  @override
  Future<void> agentConfirmRoutines(
    String name,
    List<BridgeArrivedChoice> routines, {
    bool outside = false,
  }) async {
    calls.add('${outside ? 'take over' : 'manage'} $name ${_chosen(routines)}');
    await hook('agentConfirmRoutines');
    onManaged?.call();
  }

  @override
  Future<void> agentStartRoutines(
    String name,
    List<BridgeArrivedChoice> routines,
  ) async {
    calls.add('start $name ${_chosen(routines)}');
    onManaged?.call();
    await hook('agentStartRoutines');
  }

  @override
  Future<BridgeAddedRoutine> agentRoutineAdd(
    String name,
    String id,
    String title,
    String prompt,
    BridgeSchedule schedule,
    BridgeDelivery delivery,
  ) async {
    taskIds.add(id);
    await hook('agentRoutineAdd');
    calls.add(
      'agent routine $name $title ${schedule.kind.name}'
      '${delivery == .queue ? '' : ' ${delivery.name}'}',
    );
    return BridgeAddedRoutine(
      id: 'task-9',
      webhook: schedule.kind == .webhook
          ? 'http://127.0.0.1:3773/api/hooks/task-9/secret'
          : null,
    );
  }

  @override
  Future<String> agentMention(
    String root,
    String name,
    String thread,
    String text,
  ) async {
    calls.add('agent mention $name $thread $text');
    return 'msg-1';
  }

  @override
  Future<List<BridgeMention>> agentMentions(String thread) async {
    await hook('agentMentions');
    return mentionList;
  }
}

BridgeAgent agentOf(
  String name, {
  String? id,
  bool named = true,
  String? title,
  String icon = '',
  String? thread,
  List<String>? threads,
  int? nextRunMs,
  String? set,
  BridgePermissions permissions = .fullAccess,
  BridgeElsewhere? elsewhere,
}) => BridgeAgent(
  id: id ?? 'agent-$name',
  setId: set,
  name: name,
  title: title ?? name,
  icon: icon,
  named: named,
  root: '/work/acme-api',
  model: const BridgeModelChoice(
    instance: 'codex',
    model: 'gpt-6.1',
    optionIds: [],
    values: [],
  ),
  permissions: permissions,
  memory: '/home/agents/agent-$name/memory',
  thread: thread ?? 'thread-$name',
  threads: threads ?? [thread ?? 'thread-$name'],
  nextRunMs: nextRunMs,
  elsewhere: elsewhere,
);

class FakeSession({@override var String id = 'thread-1'})
    with CallHooks, HeldOpen
    implements SessionBackend {
  BridgeHandoff? handoff;

  final _events = StreamController<BridgeEvent>.broadcast();
  BridgeSnapshot current = snapshotOf();
  List<BridgeTurn> turnList = [];
  List<BridgeFileChange> changes = [];
  List<BridgeDiffSection> repositoryChanges = [];
  bool incomplete = false;
  Set<String> cut = {};
  Map<String, String> patches = {};
  BridgeThreadTools? tools;
  final turned = <Map<String, bool>>[];
  List<BridgeInstructionSource> instructionSources = const [];
  BridgeStatistics stats = statisticsOf();
  BridgeContext? contextWindow;
  BridgeModelChoice? chosen;
  final forks = <String>[];
  String sessionTitle = 'Session';
  FakeGit gitBackend = FakeGit();
  String revertedPrompt = '';
  Object? sendError;
  Object? modelError;
  final confirmed = <int>[];
  final _firstRead = <String>{};
  List<BridgeLocalServer> serverList = [];
  List<BridgeRepository> repositoryList = [];
  List<BridgeProjectScript> scriptList = [];
  final serverUpdates = StreamController<List<BridgeLocalServer>>.broadcast();
  List<BridgeAutomation> automationList = [];
  final automationUpdates =
      StreamController<List<BridgeAutomation>>.broadcast();
  var visits = 0;
  BridgeLineage family = lineageOf();
  final lineageUpdates = StreamController<BridgeLineage>.broadcast();
  BridgeUsageLimits? limits;
  List<String> editorList = const ['cursor', 'vscode'];
  bool closed = false;
  FakeAgentHost? _host;

  @override
  bool get refuses => closed || (_host?.closed ?? false);

  void emit(BridgeEvent event) {
    final ofTurns = const {
      BridgeEventKind.turnStarted,
      BridgeEventKind.turnsChanged,
      BridgeEventKind.turnCompleted,
      BridgeEventKind.turnAborted,
    }.contains(event.kind);
    if (ofTurns) {
      _events.add(
        turnsChanged(
          event.sequence,
          turnList,
          order: [for (final turn in turnList) turn.number],
        ),
      );
    }
    if (event.kind != .turnsChanged) _events.add(event);
  }

  void tell(BridgeEvent event) => _events.add(event);

  void fail(Object error) => _events.addError(error);

  @override
  void end() => closed = true;

  void _openOn(FakeAgentHost host, String thread) {
    _host = host;
    id = thread;
    closing = closed = false;
  }

  @override
  Future<BridgeSubscription> subscribe() async {
    await hook('subscribe');
    return BridgeSubscription(id: 1, snapshot: _current());
  }

  @override
  Stream<BridgeEvent> events(int subscription) {
    late final StreamSubscription<BridgeEvent> source;
    late final StreamController<BridgeEvent> controller;
    controller = StreamController(
      onListen: () => source = _events.stream.listen(
        controller.add,
        onError: controller.addError,
      ),
      onCancel: () async => unawaited(source.cancel()),
    );
    return controller.stream;
  }

  @override
  Future<void> confirmApplied(int applied) async {
    await hook('confirmApplied');
    confirmed.add(applied);
  }

  @override
  Future<BridgeSnapshot> snapshot() async {
    await hook('snapshot');
    return _current(handoff: handoff);
  }

  BridgeSnapshot _current({BridgeHandoff? handoff}) => snapshotOf(
    sequence: current.sequence,
    turns: current.turns.isEmpty ? turnList : current.turns,
    transcript: current.transcript,
    requests: current.requests,
    handoff: handoff ?? current.handoff,
    activity: current.activity,
    tools: tools,
    instructions: instructionSources,
    earlier: current.earlier,
    start: current.start,
  );

  final earlierItems = <String, BridgeEarlierItems>{};

  @override
  Future<BridgeEarlierItems> earlier(String cursor) async {
    calls.add('earlier $cursor');
    await hook('earlier');
    if (refuses) throw StateError('Not now.');
    return earlierItems[cursor]!;
  }

  @override
  void dropEarlier() => calls.add('drop earlier');

  final sentModels = <BridgeModelChoice?>[];
  final reviewComments = <BridgeReviewComment>[];
  final previewAnnotations = <BridgePreviewAnnotation>[];
  final threads = <BridgeThreadReference>[];

  @override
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
  }) async {
    calls.add(
      '${steer ? 'steer' : 'send'}${fresh ? ' fresh' : ''}'
      '${compact ? ' compact' : ''} $text${_attached(attachments)}',
    );
    sentModels.add(model);
    await hook('send');
    if (sendError case final error?) throw error;
    this.reviewComments.addAll(reviewComments);
    this.previewAnnotations.addAll(previewAnnotations);
    this.threads.addAll(threads);
  }

  bool setupCancelled = true;

  @override
  Future<bool> cancelSetup() async {
    calls.add('cancelSetup');
    return setupCancelled;
  }

  @override
  Future<void> retrySetup(int turn) async {
    calls.add('retry setup $turn');
    await hook('retry setup');
  }

  @override
  Future<void> stop() async {
    calls.add('stop');
    await hook('stop');
  }

  @override
  Future<List<BridgeTurn>> turns() async {
    await hook('turns');
    return turnList;
  }

  @override
  Future<BridgeTurnDiff> turnDiff(
    int from,
    int to, {
    required bool hideWhitespace,
  }) async {
    calls.add('changes $from..$to');
    return .new(
      sections: [
        if (changes.isNotEmpty) .new(name: '', folder: '', files: changes),
        ...repositoryChanges,
      ],
      incomplete: incomplete,
    );
  }

  @override
  Future<BridgeFilePatch> turnPatch(
    int from,
    int to,
    String path, {
    required bool hideWhitespace,
  }) async => _patchOf(patches[path], cut: cut.contains(path));

  @override
  Future<String> revert(int turn, {required bool restoreFiles}) async {
    calls.add('revert $turn files=$restoreFiles');
    return revertedPrompt;
  }

  @override
  Future<void> fork(int turn, String thread) async {
    calls.add('fork $turn');
    forks.add(thread);
    await hook('fork');
  }

  final sideChats = <String>[];
  String? asideError;

  @override
  Future<void> sideChat(String thread) async {
    calls.add('side chat');
    await hook('sideChat');
    sideChats.add(thread);
    final host = _host!;
    host.sessions[thread] = FakeSession(id: thread)..sendError = asideError;
    host.threadList = [
      ...host.threadList,
      threadOf(
        thread,
        title: 'Side chat',
        signals: signalsOf(sideChatOf: id),
      ),
    ];
  }

  @override
  Future<void> respond(String request, String decision) async {
    calls.add('respond $request $decision');
    await hook('respond $request');
  }

  @override
  Future<void> answer(
    String request,
    List<BridgeQuestionAnswer> answers,
  ) async => calls.add(
    'answer $request ${[for (final a in answers) '${a.question}=${a.values.join('+')}'].join(' ')}',
  );

  @override
  Future<void> dismiss(String request) async => calls.add('dismiss $request');

  @override
  Future<void> answerSecret(
    String request,
    List<BridgeSecretValue> values,
  ) async {
    calls.add(
      'answerSecret $request ${[for (final v in values) '${v.field}=${v.value}'].join(' ')}',
    );
    await hook('answerSecret $request');
  }

  BridgeMcpSignInPage mcpSignInPage = const BridgeMcpSignInPage(
    providerThread: 'started',
    url: 'https://mcp.example/authorize?state=s1',
  );
  int mcpSignedInMs = 0;

  @override
  Future<BridgeMcpSignInPage> startMcpSignIn(String server) async {
    calls.add('startMcpSignIn $server');
    await hook('startMcpSignIn $server');
    return mcpSignInPage;
  }

  @override
  Future<int> finishMcpSignIn(
    String server,
    String providerThread,
    String address,
  ) async {
    calls.add('finishMcpSignIn $server $providerThread $address');
    await hook('finishMcpSignIn $server');
    return mcpSignedInMs;
  }

  @override
  Future<void> declineSecret(String request) async {
    calls.add('declineSecret $request');
    await hook('declineSecret $request');
  }

  @override
  Future<BridgeStatistics> statistics() async {
    await hook('statistics');
    return stats;
  }

  @override
  Future<BridgeContext?> context() async {
    await hook('context');
    return contextWindow;
  }

  @override
  Future<BridgeModelChoice?> model() async => chosen;

  BridgePermissions? mode = .fullAccess;

  @override
  Future<BridgePermissions?> permissions() async {
    await hook('permissions');
    return mode;
  }

  @override
  Future<void> setModel(BridgeModelChoice model) async {
    await hook('setModel');
    calls.add('model ${model.model}');
    if (modelError case final error?) throw error;
    chosen = model;
  }

  @override
  Future<void> setTools(
    BridgeSetChoice choice,
    BridgeToolChanges changes,
    List<BridgeToolSwitch> turned,
  ) async {
    this.turned.add({for (final tool in turned) tool.name: tool.enabled});
    await hook('setTools');
    calls.add('tools ${choice.id ?? choice.kind.name}');
    tools = BridgeThreadTools(
      kind: choice.kind == .oneSet ? .oneSet : .noSet,
      setId: choice.id,
      changes: changes,
      pending: false,
    );
  }

  @override
  Future<void> sendQueuedNow(int turn) async => calls.add('send now $turn');

  @override
  Future<void> editQueued(int turn, String text) async {
    await hook('editQueued');
    calls.add('edit $turn $text');
  }

  @override
  Future<void> cancelQueued(int turn) async {
    calls.add('cancel $turn');
    whenCancelled?.call();
    await hook('cancelQueued');
  }

  void Function()? whenCancelled;

  @override
  bool outcomeUnknown(Object error) => '$error'.contains('before it answered');

  @override
  Future<void> moveQueued(int turn, int? before) async {
    calls.add('move $turn before $before');
    await hook('moveQueued');
  }

  @override
  Future<String> title() async {
    final title = sessionTitle;
    await hook('title');
    return title;
  }

  bool isBuiltIn = false;

  @override
  Future<bool> builtIn() async => isBuiltIn;

  @override
  Future<String?> worktree() async => null;

  @override
  GitBackend git() => gitBackend._openIn(this);

  final repositoryGits = <String, FakeGit>{};

  @override
  GitBackend repositoryGit(String repository) =>
      repositoryGits.putIfAbsent(repository, FakeGit.new)._openIn(this);

  @override
  Future<void> setBranch(String branch, {String? worktree}) async {
    await hook('setBranch');
    calls.add('branch $branch worktree=$worktree');
  }

  @override
  Future<String> exportRecord({
    required String host,
    required String day,
  }) async {
    calls.add('export $host $day');
    return '/Downloads/$day';
  }

  Stream<T> _changes<T>(String section, Stream<T> Function() changes) =>
      _firstRead.contains(section)
      ? changes()
      : Stream.error(
          StateError('Subscribe to the $section before streaming them.'),
        );

  @override
  Future<List<BridgeRepository>> repositories() async {
    await hook('repositories');
    return repositoryList;
  }

  @override
  Future<List<BridgeProjectScript>> projectScripts() async => scriptList;

  @override
  Future<List<BridgeLocalServer>> servers() async {
    _firstRead.add('servers');
    return serverList;
  }

  @override
  Stream<List<BridgeLocalServer>> serverChanges() =>
      _changes('servers', () => serverUpdates.stream);

  @override
  Future<void> stopServer(int pid, int port) async =>
      calls.add('stop server $pid $port');

  List<BridgeServerBrowserTab> browserTabList = [];
  final browserTabUpdates =
      StreamController<List<BridgeServerBrowserTab>>.broadcast();
  final browserViews = <String, StreamController<BridgeBrowserViewItem>>{};
  final browserInputs = <Map<String, Object?>>[];
  BridgeServerBrowserTab Function(String? url, BridgeBrowserViewport? viewport)?
  onBrowserOpen;
  Object? browserError;

  @override
  Future<List<BridgeServerBrowserTab>> browserTabs() async {
    _firstRead.add('browser tabs');
    return browserTabList;
  }

  @override
  Stream<List<BridgeServerBrowserTab>> browserTabChanges() =>
      _changes('browser tabs', () => browserTabUpdates.stream);

  @override
  Future<BridgeServerBrowserTab> browserOpen({
    String? url,
    BridgeBrowserViewport? viewport,
    String? colorScheme,
    double? zoomFactor,
  }) async {
    calls.add(
      'browser open ${url ?? ''}${viewport == null ? '' : ' ${viewport.kind.name} ${viewport.width}x${viewport.height}'}'
      '${colorScheme == null ? '' : ' $colorScheme'}'
      '${zoomFactor == null ? '' : ' at $zoomFactor'}',
    );
    if (browserError case final error?) throw error;
    return onBrowserOpen?.call(url, viewport) ??
        browserTabOf('opened', url: url);
  }

  @override
  Future<void> browserClose(String tab) async {
    calls.add('browser close $tab');
    if (browserError case final error?) throw error;
  }

  @override
  Future<void> browserAdjust(
    String tab, {
    String? colorScheme,
    double? zoomFactor,
    bool hardReload = false,
    String? clear,
  }) async => calls.add(
    'browser adjust $tab${colorScheme == null ? '' : ' scheme $colorScheme'}'
    '${zoomFactor == null ? '' : ' zoom $zoomFactor'}'
    '${hardReload ? ' hard reload' : ''}${clear == null ? '' : ' clear $clear'}',
  );

  @override
  Future<void> browserResize(
    String tab,
    BridgeBrowserViewport viewport,
  ) async => calls.add(
    'browser resize $tab ${viewport.kind.name} ${viewport.width}x${viewport.height}',
  );

  @override
  Stream<BridgeBrowserViewItem> browserView(
    String connection,
    String tab, {
    required int width,
    required int height,
  }) {
    calls.add('browser view $tab ${width}x$height');
    final view = StreamController<BridgeBrowserViewItem>();
    browserViews[connection] = view;
    view.onCancel = () => _stopStream('browser view stop $tab');
    return view.stream;
  }

  void _stopStream(String call) {
    if (!refuses) calls.add(call);
  }

  @override
  Future<void> browserInput(
    String connection,
    Map<String, Object?> message,
  ) async => browserInputs.add(message);

  @override
  Future<String> browserDownloadSave(String tab, String id, String name) async {
    calls.add('browser save $tab $id $name');
    if (browserError case final error?) throw error;
    return '/Users/ana/Downloads/$name';
  }

  Completer<void>? uploadGate;

  @override
  Future<void> browserUpload(
    String tab,
    String chooser,
    List<BridgeBrowserUpload> files,
  ) async {
    calls.add(
      'browser upload $tab $chooser '
      '${[for (final file in files) '${file.path} ${file.mimeType}']}',
    );
    await uploadGate?.future;
    if (browserError case final error?) throw error;
  }

  @override
  Future<void> previewOpen(int port) async {
    await hook('preview open');
    calls.add('preview open $port');
  }

  @override
  Future<void> previewClose() async => calls.add('preview close');

  @override
  Stream<List<BridgeAutomation>> automations() => Stream.multi((heard) {
    heard
      ..add(automationList)
      ..onCancel = automationUpdates.stream.listen(heard.add).cancel;
  });

  @override
  Future<void> setAutomationEnabled(
    String id,
    String createdAt, {
    required bool enabled,
  }) async {
    calls.add('automation $id $createdAt enabled=$enabled');
    await hook('setAutomationEnabled');
  }

  @override
  Future<void> setAutomationDelivery(
    String id,
    String createdAt,
    BridgeDelivery delivery,
  ) async {
    calls.add('automation $id $createdAt delivery=${delivery.name}');
    await hook('setAutomationDelivery');
  }

  @override
  Future<void> runAutomationNow(String id, String createdAt) async {
    calls.add('run automation $id $createdAt');
    await hook('runAutomationNow');
  }

  @override
  Future<void> visit() async => visits++;

  @override
  Future<BridgeLineage> lineage() async {
    _firstRead.add('lineage');
    return family;
  }

  @override
  Stream<BridgeLineage> lineageChanges() =>
      _changes('lineage', () => lineageUpdates.stream);

  @override
  Future<void> mergeBack() async {
    await hook('mergeBack');
    calls.add('merge back');
  }

  @override
  Future<void> disconnect() async => calls.add('disconnect');

  @override
  Future<void> restartSession() async => calls.add('restart session');

  @override
  Future<void> stopSubagent(String id) async => calls.add('stop subagent $id');

  @override
  Future<BridgeUsageLimits?> usageLimits() async => limits;

  List<BridgeProviderLimits> sources = const [];

  @override
  Future<List<BridgeProviderLimits>> sourceLimits() async => sources;

  @override
  Future<List<String>> editors() async => editorList;

  @override
  Future<void> openInEditor(String editor) async =>
      calls.add('open in editor $editor');

  @override
  Future<BridgeHostResources> hostResources() async =>
      const BridgeHostResources(
        cpuUtilization: 0.25,
        cpuCount: 8,
        availableMemoryBytes: 4294967296,
        totalMemoryBytes: 17179869184,
        diskFreeBytes: 107374182400,
        diskTotalBytes: 214748364800,
      );

  final commandOutputs = <int, StreamController<BridgeCommandOutput>>{};

  @override
  Stream<BridgeCommandOutput> commandOutput(int item) {
    calls.add('output $item');
    return commandOutputs
        .putIfAbsent(
          item,
          () => StreamController<BridgeCommandOutput>.broadcast(
            onCancel: () => _stopStream('output stop $item'),
          ),
        )
        .stream;
  }

  final linkedThreads = <String, StreamController<BridgeLinkedThreadFrame>>{};
  final linkedOutputs = <int, BridgeCommandOutput>{};
  final linkedApplied = <int, List<int>>{};

  @override
  Future<void> linkedThreadApplied(int view, int applied) async {
    await hook('linkedThreadApplied');
    (linkedApplied[view] ??= []).add(applied);
  }

  @override
  Stream<BridgeLinkedThreadFrame> linkedThread(
    int view,
    String environment,
    String thread, {
    String? through,
  }) {
    calls.add('linked ${[environment, thread, ?through].join(' ')}');
    return linkedThreads
        .putIfAbsent(
          thread,
          () => StreamController<BridgeLinkedThreadFrame>.broadcast(
            onCancel: () => _stopStream('linked stop $thread'),
          ),
        )
        .stream;
  }

  @override
  Future<void> linkedThreadEarlier(String environment, String thread) async {
    calls.add('linked earlier $thread');
    if (refuses) throw StateError('Not now.');
  }

  @override
  Future<BridgeCommandOutput> linkedCommandOutput(
    String environment,
    String thread,
    int item,
  ) async =>
      linkedOutputs[item] ??
      (throw StateError('Output is no longer available.'));

  final terminalOutput = <String, StreamController<BridgeTerminalEvent>>{};

  StreamController<BridgeTerminalEvent> _terminal(String terminal) =>
      terminalOutput.putIfAbsent(
        terminal,
        () => StreamController<BridgeTerminalEvent>.broadcast(
          onCancel: () => _stopStream('terminal stop $terminal'),
        ),
      );

  void emitTerminal(String terminal, BridgeTerminalEvent event) =>
      _terminal(terminal).add(event);

  var terminalList = <String>[];

  @override
  Future<List<String>> terminals() async {
    await hook('terminals');
    return terminalList;
  }

  @override
  Future<void> terminalOpen(
    String terminal, {
    required int cols,
    required int rows,
  }) async {
    calls.add('terminal open $terminal ${cols}x$rows');
  }

  @override
  Stream<BridgeTerminalEvent> terminalEvents(
    String terminal, {
    required int cols,
    required int rows,
  }) => _terminal(terminal).stream;

  @override
  Future<void> terminalWrite(String terminal, String data) async =>
      calls.add('terminal write $terminal ${jsonEncode(data)}');

  @override
  Future<void> terminalResize(
    String terminal, {
    required int cols,
    required int rows,
  }) async => calls.add('terminal resize $terminal ${cols}x$rows');

  @override
  Future<void> terminalClose(String terminal) async =>
      calls.add('terminal close $terminal');

  final files = <String, String>{};
  final assets = <String, BridgeFileAsset>{};

  @override
  Future<BridgeFileListing> listFiles(String? directory) async {
    calls.add('list files ${directory ?? ''}');
    final prefix = directory == null ? '' : '$directory/';
    final children = <String, bool>{};
    for (final path in files.keys) {
      if (!path.startsWith(prefix)) continue;
      final rest = path.substring(prefix.length);
      final slash = rest.indexOf('/');
      if (slash < 0) {
        children['$prefix$rest'] = false;
      } else {
        children['$prefix${rest.substring(0, slash)}'] = true;
      }
    }
    return BridgeFileListing(
      entries: [
        for (final child in children.entries)
          FileEntry(path: child.key, directory: child.value, ignored: false),
      ],
      truncated: false,
    );
  }

  @override
  Future<BridgeFileContents> readFile(String path) async {
    calls.add('read file $path');
    await hook('read');
    final text = files[path];
    if (text == null) throw Exception('$path is not in the checkout');
    return BridgeFileContents(
      path: path,
      text: text,
      truncated: truncatedFiles.contains(path),
      readOnly: readOnlyFiles.contains(path),
    );
  }

  final truncatedFiles = <String>{};
  final readOnlyFiles = <String>{};

  @override
  Future<BridgeFileAsset> readAsset(String path) async {
    calls.add('read asset $path');
    final asset = assets[path];
    if (asset == null) throw Exception('$path is not in the checkout');
    return asset;
  }

  var refusesParts = false;

  @override
  Future<BridgeFilePart> readAssetPart(
    String path,
    int offset,
    int length,
  ) async {
    calls.add('read part $path $offset+$length');
    final bytes = assets[path]?.bytes;
    if (bytes == null || refusesParts) throw 'no parts';
    return BridgeFilePart(
      size: bytes.length,
      bytes: .sublistView(bytes, offset, offset + length),
    );
  }

  final databases = <String, FakeDatabase>{};

  @override
  Future<FileDatabase> openDatabase(String path) async {
    calls.add('open database $path');
    await hook('database');
    return databases[path] ?? (throw 'preview-failed');
  }

  @override
  Future<BridgeContentSearch> searchContents(
    String query, {
    required bool caseSensitive,
    required bool wholeWord,
    required bool regex,
  }) async {
    calls.add('search contents $query');
    final body = regex ? query : RegExp.escape(query);
    final RegExp pattern;
    try {
      pattern = RegExp(
        wholeWord ? '\\b$body\\b' : body,
        caseSensitive: caseSensitive,
      );
    } on FormatException {
      return const BridgeContentSearch(
        matches: [],
        truncated: false,
        regexError: 'Invalid regular expression',
      );
    }
    final matches = <BridgeContentMatch>[
      for (final path in files.keys.toList()..sort())
        for (final (index, line) in files[path]!.split('\n').indexed)
          if (pattern.hasMatch(line))
            BridgeContentMatch(
              path: path,
              line: index + 1,
              text: line,
              spans: [
                for (final found in pattern.allMatches(line))
                  BridgeTextSpan(start: found.start, end: found.end),
              ],
            ),
    ];
    return BridgeContentSearch(
      matches: matches.take(200).toList(),
      truncated: matches.length > 200,
      regexError: null,
    );
  }

  @override
  Future<String> saveFile(String path) async {
    calls.add('save file $path');
    return '/Downloads/${path.split('/').last}';
  }

  Object? writeError;
  final renderPages = <String, String>{};

  final media = <String, BridgeFileAsset>{};
  Object? limitError;

  BridgeFileAsset _media(String key) {
    calls.add('media $key');
    return media[key] ?? (throw Exception('$key is not stored'));
  }

  @override
  Future<BridgeFileAsset> attachmentMedia(BridgeAttachment file) async =>
      _media(file.id);

  @override
  Future<String> saveAttachment(BridgeAttachment file) async {
    calls.add('save attachment ${file.id}');
    return '/Downloads/${file.name}';
  }

  @override
  Future<BridgeFileAsset> fileMedia(String path) async => _media(path);

  @override
  Future<String> saveMedia(String path) async {
    calls.add('save media $path');
    return '/Downloads/${path.split('/').last}';
  }

  @override
  Future<void> recoverFromLimit({bool? resume, bool? snooze}) async {
    calls.add('recover resume=$resume snooze=$snooze');
    await hook('recover');
    if (limitError case final error?) throw error;
  }

  @override
  Future<String> htmlRenderPage(String attachment, String title) async {
    calls.add('render page $attachment');
    final page = renderPages[attachment];
    if (page == null) throw Exception('$attachment is not stored');
    return page;
  }

  @override
  Future<void> writeFile(String path, String contents) async {
    calls.add('write file $path');
    await hook('write');
    if (writeError case final error?) throw error;
    files[path] = contents;
  }

  BridgeFileShell fileShellValue = const BridgeFileShell(
    folder: '/work/acme',
    reveal: 'finder',
    remoteTargets: [],
  );

  @override
  Future<BridgeFileShell> fileShell() async => fileShellValue;

  @override
  Future<void> openPath(
    String path,
    String editor, {
    required bool reveal,
  }) async =>
      calls.add(['open path $path $editor', if (reveal) 'reveal'].join(' '));
}

class FakeGit({BridgeGitStatus? status}) with CallHooks implements GitBackend {
  this : current = status ?? gitStatusOf();
  BridgeGitStatus current;
  final statuses = StreamController<BridgeGitStatus>.broadcast();
  List<BridgeRef> refList = [refOf('main', current: true, isDefault: true)];
  List<BridgeFileChange> changes = [];
  Map<String, String> patches = {};
  List<BridgeGitProgress> steps = [progressOf(.finished, 'Done')];
  Object? refError;
  List<BridgeFileChange> branchFiles = [];
  String? mergeBase;
  bool incomplete = false;
  Set<String> cut = {};
  BranchCommits commits = const BranchCommits(commits: [], truncated: false);
  List<FileEntry> pathList = [];
  BridgePullRequestDetail? detail;
  bool closed = false;
  CallHooks? _within;

  @override
  bool get refuses => _within?.refuses ?? false;

  @override
  bool get open => !closed && !refuses;

  FakeGit _openIn(CallHooks within) => this.._within = within;

  @override
  void close() => closed = true;

  void change(BridgeGitStatus next) {
    current = next;
    statuses.add(next);
  }

  @override
  Future<BridgeGitStatus> status() async => current;

  @override
  Stream<BridgeGitStatus> watch() =>
      refuses ? throw StateError('refused after close: watch') : _watched();

  Stream<BridgeGitStatus> _watched() async* {
    await _gated('watch');
    yield current;
    yield* statuses.stream;
  }

  @override
  Future<BridgeRefs> refs(
    String query, {
    int cursor = 0,
    int limit = 50,
  }) async {
    await hook('refs');
    if (refError case final error?) throw error;
    final found = [
      for (final ref in refList)
        if (ref.name.contains(query)) ref,
    ];
    return BridgeRefs(refs: found.take(limit).toList(), total: found.length);
  }

  List<BridgeRemoteBranch> remoteBranchList = [];

  @override
  Future<BridgeRemoteBranches> remoteBranches(
    String query, {
    int cursor = 0,
    int limit = 50,
  }) async {
    calls.add('branches $query');
    final found = [
      for (final branch in remoteBranchList)
        if (branch.shown.contains(query)) branch,
    ];
    return BridgeRemoteBranches(
      branches: found.skip(cursor).take(limit).toList(),
      next: cursor + limit < found.length ? cursor + limit : null,
      total: found.length,
      problems: const [],
    );
  }

  @override
  Future<List<FileEntry>> searchEntries(String query, int limit) async {
    final found = [
      for (final entry in pathList)
        if (entry.path.contains(query)) entry,
    ].take(limit).toList();
    await hook('searchEntries');
    return found;
  }

  @override
  Future<void> switchTo(String name) async {
    calls.add('switch $name');
    if (refError case final error?) throw error;
  }

  @override
  Future<void> createBranch(String name) async {
    calls.add('create $name');
    if (refError case final error?) throw error;
  }

  @override
  Future<void> init() async {
    await hook('init');
    calls.add('init');
  }

  @override
  Future<(String, String)> pull() async {
    await hook('pull');
    calls.add('pull');
    return ('Pulled', 'Up to date');
  }

  @override
  Stream<BridgeGitProgress> run(
    GitAction action, {
    String? message,
    List<String>? files,
    bool featureBranch = false,
  }) {
    calls.add(
      'run ${action.name} message=$message files=${files?.join(',')} feature=$featureBranch',
    );
    return Stream.fromIterable(steps);
  }

  @override
  Future<BridgeDiffFiles> diffFiles(
    BridgeDiffSource source, {
    required bool hideWhitespace,
  }) async {
    calls.add('files of ${source.kind.name} ${source.reference}');
    return .new(
      files: source.kind == .workingTree ? changes : branchFiles,
      source: .new(
        kind: source.kind,
        reference: source.reference,
        mergeBase: mergeBase,
      ),
      incomplete: incomplete,
    );
  }

  @override
  Future<BridgeFilePatch> filePatch(
    BridgeDiffSource source,
    BridgeFileChange file, {
    required bool hideWhitespace,
  }) async {
    calls.add('patch of ${file.path} since ${source.mergeBase}');
    return _patchOf(patches[file.path], cut: cut.contains(file.path));
  }

  @override
  Future<ResolvedPullRequest> resolvePullRequest(String reference) async {
    await hook('resolvePullRequest');
    calls.add('resolve $reference');
    return const ResolvedPullRequest(
      number: 42,
      title: 'Add a feature',
      url: 'https://github.com/o/r/pull/42',
      base: 'main',
      head: 'feature',
      state: 'open',
    );
  }

  @override
  Future<BridgeCheckedOut> checkOutPullRequest(
    String reference, {
    required bool worktree,
  }) async {
    await hook('checkOutPullRequest');
    calls.add('check out $reference worktree=$worktree');
    return BridgeCheckedOut(
      branch: 'feature',
      worktree: worktree ? '/worktrees/feature' : null,
    );
  }

  @override
  Future<void> publish(
    String provider,
    String repository, {
    required bool public,
  }) async {
    await hook('publish');
    calls.add('publish $provider $repository public=$public');
  }

  @override
  Future<BranchCommits> branchCommits(String? baseRef) async {
    await hook('commits');
    return commits;
  }

  @override
  Future<BridgePullRequestDetail> pullRequest(int number) async {
    await hook('pullRequest');
    return detail ?? pullRequestDetailOf(number: number);
  }

  List<PullRequestSummary> listed = [];
  List<String> listProblems = [];

  final pullRequestProjects = <List<String>>[];
  final issueProjects = <String?>[];

  @override
  Future<BridgePullRequestListing> pullRequests(
    BridgePullRequestFilter filter,
  ) async {
    pullRequestProjects.add(filter.projects);
    calls.add(
      [
        'list',
        filter.state,
        filter.involvement,
        filter.draft,
        filter.review,
        filter.checks,
        filter.query,
      ].whereType<String>().join(' '),
    );
    if (filter.cursors case final cursors? when cursors.isNotEmpty) {
      await hook('listMore');
      return BridgePullRequestListing(
        pullRequests: listedNext,
        problems: [],
        nextCursors: [],
      );
    }
    return BridgePullRequestListing(
      pullRequests: listed,
      problems: listProblems,
      nextCursors: listNext,
      reason: listReason,
    );
  }

  List<PullRequestSummary> listedNext = [];
  List<BridgeListCursor>? listNext;
  ReadProblem? listReason;

  BridgeIssueListing issueListing = const BridgeIssueListing(
    issues: [],
    problems: [],
    projects: [],
    scopes: [],
    trackers: [],
    nextCursors: [],
  );
  final issuePages = <String, BridgeIssueListing>{};
  final issueListings = <String, BridgeIssueListing>{};
  List<IssueThread> issueThreadList = [];
  BridgeIssueDetail? issueDetail;
  final issueDetails = <String, BridgeIssueDetail>{};
  BridgeIssueCommentPage issuePage = const BridgeIssueCommentPage(comments: []);
  BridgeIssueCandidates issueChoices = const BridgeIssueCandidates(
    labels: [],
    assignees: [],
    truncated: false,
  );

  @override
  Future<BridgeIssueCommentPage> issueComments(
    IssueRef reference,
    String cursor,
  ) async {
    calls.add('issue ${reference.key} older $cursor');
    return issuePage;
  }

  final commentedOn = <IssueRef>[];

  @override
  Future<void> commentOnIssue(
    IssueRef reference,
    String body, {
    String? audience,
  }) async {
    await hook('commentOnIssue');
    commentedOn.add(reference);
    calls.add(
      'issue ${reference.key} comment $body${audience == null ? '' : ' to $audience'}',
    );
  }

  @override
  Future<void> reactToIssue(
    IssueRef reference, {
    String? subject,
    required String content,
    required bool reacted,
  }) async {
    calls.add(
      'issue ${reference.key} ${reacted ? 'react' : 'unreact'} $content${subject == null ? '' : ' on $subject'}',
    );
    await hook('reactToIssue');
  }

  @override
  Future<List<IssueThread>> issueThreads(IssueRef reference) async {
    calls.add('issue ${reference.key} threads');
    await hook('issueThreads');
    return issueThreadList;
  }

  @override
  Future<void> updateIssue(IssueRef reference, IssueEdit edit) async {
    await hook('updateIssue');
    calls.add(
      [
        'issue ${reference.key} update',
        if (edit.title case final title?) 'title=$title',
        if (edit.body case final body?) 'body=$body',
        if (edit.labels case final labels?) 'labels=${labels.join(',')}',
        if (edit.assignees case final people?) 'assignees=${people.join(',')}',
      ].join(' '),
    );
  }

  @override
  Future<void> setIssueState(IssueRef reference, String state) async {
    await hook('setIssueState');
    calls.add('issue ${reference.key} state $state');
  }

  @override
  Future<BridgeIssueCandidates> issueCandidates(
    IssueScope scope, {
    String? query,
  }) async {
    calls.add('candidates ${scope.scope}');
    await hook('issueCandidates');
    return issueChoices;
  }

  @override
  Future<BridgeIssueListing> issues(BridgeIssueQuery query) async {
    issueProjects.add(query.project);
    calls.add(
      [
        'issues',
        query.state,
        query.involvement,
        query.query,
        if (query.labels.isNotEmpty) 'labels=${query.labels.join(',')}',
        if (query.assignee case final assignee?) 'assignee=$assignee',
        if (query.sort case final sort?) 'sort=$sort',
        if (query.hiddenProjects.isNotEmpty)
          'hidden=${query.hiddenProjects.join(',')}',
        if (query.host case final host?) 'host=$host',
        if (query.cursors.isNotEmpty)
          'cursors=${query.cursors.map((c) => c.cursor).join(',')}',
      ].whereType<String>().join(' '),
    );
    if (query.cursors.isNotEmpty) await hook('issuesMore');
    final listed = query.cursors.isEmpty
        ? issueListings[query.involvement] ?? issueListing
        : issuePages[query.cursors.map((c) => c.cursor).join(',')]!;
    await hook('issues');
    return listed;
  }

  @override
  Future<BridgeIssueDetail> issue(IssueRef reference) async {
    calls.add('issue ${reference.key}');
    final read = issueDetails[reference.key] ?? issueDetail!;
    await hook('issue');
    return read;
  }

  @override
  Future<void> runPullRequestAction(
    int number,
    String action, {
    String? mergeMethod,
    String? updateMethod,
    String? expectedHeadSha,
    BridgeStackHeads? stack,
  }) async {
    await hook('runPullRequestAction');
    calls.add(
      'pr $number $action merge=$mergeMethod'
      '${updateMethod == null ? '' : ' update=$updateMethod'}'
      '${expectedHeadSha == null ? '' : ' head=$expectedHeadSha'}'
      '${stack == null ? '' : ' stack=${stack.number}:'
                '${stack.heads.map((head) => '${head.number}@${head.headSha}').join(',')}'}',
    );
  }

  Completer<void>? worktreeGate;

  @override
  Future<BridgeCheckedOut> pullRequestWorktree(String url) async {
    calls.add('pr worktree $url');
    await worktreeGate?.future;
    return const BridgeCheckedOut(branch: 'feature', worktree: '/worktrees/pr');
  }

  List<BridgePullRequestFile> changedFiles = [];
  List<TimelineEvent> timeline = [];

  @override
  Future<BridgePullRequestDiff> pullRequestFiles(
    int number, {
    String? commit,
  }) async {
    await hook('pullRequestFiles');
    if (commit != null) calls.add('pr $number files $commit');
    return BridgePullRequestDiff(
      files: pullRequestCommitFiles[commit] ?? changedFiles,
      more: moreFiles,
    );
  }

  bool moreFiles = false;

  Map<String, List<BridgePullRequestFile>> pullRequestCommitFiles = {};
  BridgeReviewGuide guide = const BridgeReviewGuide();

  @override
  Future<void> updatePullRequestComment(
    int number,
    String comment,
    String body,
  ) async {
    await hook('updatePullRequestComment');
    calls.add('pr $number comment $comment edit $body');
  }

  @override
  Future<BridgeReviewGuide> reviewGuide(int number) async {
    await hook('reviewGuide');
    return guide;
  }

  @override
  Future<void> generateReviewGuide(int number) async {
    await hook('generateReviewGuide');
    calls.add('pr $number guide');
  }

  @override
  Future<PullRequestActivity> pullRequestActivity(int number) async =>
      PullRequestActivity(
        events: timeline,
        reactions: bodyReactions,
        truncated: activityTruncated,
      );

  @override
  Future<PullRequestArtifacts> pullRequestArtifacts(ArtifactPage at) async {
    calls.add('artifacts ${at.page} of ${at.head}');
    await hook('pullRequestArtifacts');
    return artifacts[at.page - 1];
  }

  @override
  Future<BridgeArtifactHtml?> pullRequestArtifactHtml(
    ArtifactPage at,
    int artifact,
    String updated,
  ) async {
    calls.add('artifact $artifact of page ${at.page} from $updated');
    await hook('pullRequestArtifactHtml');
    return artifactHtml;
  }

  List<PullRequestArtifacts> artifacts = const [
    PullRequestArtifacts(items: [], more: false),
  ];
  BridgeArtifactHtml? artifactHtml;
  List<Reaction> bodyReactions = [];
  bool activityTruncated = false;
  final sizes = <int, LineCount>{};
  final measured = <int>[];
  PullRequestStack? stack;
  BridgeReviewerCandidates reviewerChoices = const BridgeReviewerCandidates(
    candidates: [],
    truncated: false,
  );
  final reviewerSearches = <String, BridgeReviewerCandidates>{};
  BridgeLabelCandidates labelChoices = const BridgeLabelCandidates(
    candidates: [],
    truncated: false,
  );

  @override
  Future<List<LineCount?>> pullRequestSizes(List<PullRequestAt> pulls) async {
    await hook('pullRequestSizes');
    measured.addAll(pulls.map((pull) => pull.number));
    return [for (final pull in pulls) sizes[pull.number]];
  }

  @override
  Future<void> forgetPullRequest(int number) async {
    await hook('forgetPullRequest');
    calls.add('pr $number forget');
  }

  @override
  Future<PullRequestStack?> pullRequestStack(int number) async {
    await hook('pullRequestStack');
    return stack;
  }

  @override
  Future<void> updatePullRequest(int number, PullRequestEdit edit) async {
    await hook('updatePullRequest');
    calls.add(
      [
        'pr $number edit',
        if (edit.title case final title?) 'title=$title',
        if (edit.body case final body?) 'body=$body',
        if (edit.maintainerEdits case final allowed?) 'maintainers=$allowed',
      ].join(' '),
    );
  }

  @override
  Future<void> reactToPullRequest(
    int number, {
    String? subject,
    required String content,
    required bool reacted,
  }) async {
    await hook('reactToPullRequest');
    calls.add('pr $number react ${subject ?? 'body'} $content $reacted');
  }

  @override
  Future<BridgeReviewerCandidates> reviewerCandidates(
    int number, {
    String? query,
  }) async {
    await hook('reviewerCandidates');
    if (query == null) return reviewerChoices;
    calls.add('pr $number reviewers $query');
    return reviewerSearches[query] ?? reviewerChoices;
  }

  @override
  Future<void> requestReviewers(
    int number,
    List<BridgeReviewer> reviewers, {
    required bool requested,
  }) async {
    await hook('requestReviewers');
    calls.add(
      'pr $number ${requested ? 'ask' : 'take back'} '
      '${reviewers.map((reviewer) => '${reviewer.kind}:${reviewer.id}').join(' ')}',
    );
  }

  @override
  Future<BridgeLabelCandidates> labelCandidates(int number) async {
    await hook('labelCandidates');
    return labelChoices;
  }

  @override
  Future<void> setPullRequestLabels(
    int number,
    List<String> labels, {
    required bool applied,
  }) async {
    await hook('setPullRequestLabels');
    calls.add('pr $number labels ${applied ? '+' : '-'}${labels.join(',')}');
  }

  @override
  Future<void> submitPullRequestReview(
    int number,
    ReviewVerdict verdict,
    String body, {
    List<BridgeLineComment> comments = const [],
    String? expectedHeadSha,
  }) async {
    await hook('submitPullRequestReview');
    calls.add('pr $number review ${verdict.name} $body');
    reviewedHeads.add(expectedHeadSha);
    reviewed.add(comments);
  }

  final reviewed = <List<BridgeLineComment>>[];
  final reviewedHeads = <String?>[];
  List<BridgeReviewThread> threads = [];
  List<BridgeFileViewed> viewed = [];
  BridgeThreadPage threadPage = const BridgeThreadPage(comments: []);

  @override
  Future<List<BridgeReviewThread>> pullRequestThreads(int number) async {
    await hook('pullRequestThreads');
    return threads;
  }

  @override
  Future<BridgeThreadPage> pullRequestThreadComments(
    int number,
    String thread,
    String cursor,
  ) async {
    calls.add('pr $number thread $thread more $cursor');
    return threadPage;
  }

  @override
  Future<void> replyToPullRequestThread(
    int number,
    String thread,
    String body,
  ) async {
    await hook('replyToPullRequestThread');
    calls.add('pr $number thread $thread reply $body');
  }

  @override
  Future<void> resolvePullRequestThread(
    int number,
    String thread, {
    required bool resolved,
  }) async {
    await hook('resolvePullRequestThread');
    calls.add('pr $number thread $thread resolved=$resolved');
  }

  @override
  Future<List<BridgeFileViewed>> pullRequestViewed(int number) async {
    final read = viewed;
    await hook('pullRequestViewed');
    return read;
  }

  @override
  Future<void> setPullRequestViewed(
    int number,
    List<BridgeViewedChange> changes,
  ) async {
    await hook('setPullRequestViewed');
    calls.add(
      'pr $number viewed '
      '${changes.map((change) => '${change.key}=${change.viewed}').join(' ')}',
    );
  }

  @override
  Future<void> commentOnPullRequest(int number, String body) async {
    await hook('commentOnPullRequest');
    calls.add('pr $number comment $body');
  }
}

BridgeProvider providerOf({
  String instance = 'claudeAgent',
  String name = 'Claude',
  bool available = true,
  List<BridgeModel>? models,
}) => BridgeProvider(
  instance: instance,
  driver: instance,
  name: name,
  available: available,
  models: models ?? [modelOf('claude-opus-5-5', 'Claude Opus 5.5')],
);

BridgeModel modelOf(
  String id,
  String name, {
  List<BridgeModelOption>? options,
}) => BridgeModel(id: id, name: name, options: options ?? const []);

BridgeModelChoice choiceOf(String model) => BridgeModelChoice(
  instance: 'claudeAgent',
  model: model,
  optionIds: const [],
  values: const [],
);

class FakeConfigurationChanges() implements ConfigurationChanges {
  @override
  List<BridgeConfigChange> get changes => const [];
}

const acmeGitProject = BridgeHostProject(
  root: acmeRoot,
  title: 'acme-api',
  remoteUrl: 'git@github.com:acme/api.git',
);

const acmeGitLabProject = BridgeHostProject(
  root: acmeRoot,
  title: 'acme-api',
  remoteUrl: 'git@gitlab.com:acme/api.git',
);

BridgeThreadSummary threadOf(
  String id, {
  String? title,
  String? worktree,
  bool running = false,
  bool archived = false,
  int? updatedMs,
  int? visitedMs,
  BridgeThreadState? state,
  BridgeThreadPlacement? placement,
  bool regeneratingTitle = false,
  String? branch,
  BridgeThreadPullRequest? pullRequest,
  List<LinkedPullRequest>? links,
  List<LinkedIssue>? issues,
  BridgeThreadSignals? signals,
  String? provider,
  String? model,
  List<String> earlierProviders = const [],
  bool reachesLost = false,
  BridgeThreadAgent? agent,
}) => BridgeThreadSummary(
  id: id,
  agent: agent,
  reachesLost: reachesLost,
  provider: provider,
  model: model,
  earlierProviders: earlierProviders,
  links: links,
  issues: issues,
  pullRequest: pullRequest,
  title: title ?? id,
  branch: branch,
  regeneratingTitle: regeneratingTitle,
  worktree: worktree,
  running: running,
  archived: archived,
  updatedMs: updatedMs,
  visitedMs: visitedMs,
  state: state,
  placement: placement ?? placementOf(),
  signals: signals ?? signalsOf(),
);

BridgeThreadSummary copyThread(
  BridgeThreadSummary thread, {
  bool? archived,
  BridgeThreadPlacement? placement,
  BridgeThreadAgent? agent,
}) => BridgeThreadSummary(
  id: thread.id,
  agent: agent ?? thread.agent,
  provider: thread.provider,
  model: thread.model,
  earlierProviders: thread.earlierProviders,
  title: thread.title,
  updatedMs: thread.updatedMs,
  branch: thread.branch,
  worktree: thread.worktree,
  running: thread.running,
  archived: archived ?? thread.archived,
  visitedMs: thread.visitedMs,
  state: thread.state,
  placement: placement ?? thread.placement,
  regeneratingTitle: thread.regeneratingTitle,
  pullRequest: thread.pullRequest,
  links: thread.links,
  issues: thread.issues,
  signals: thread.signals,
);

BridgeThreadSignals signalsOf({
  bool child = false,
  String? sideChatOf,
  bool providerSubagent = false,
  int subagents = 0,
  int terminals = 0,
  String? request,
  String? run,
  bool failedRun = false,
  int? finishedMs,
  bool quiet = false,
  bool backgroundWake = false,
  bool autoSettleOff = false,
}) => BridgeThreadSignals(
  child: child || sideChatOf != null,
  sideChatOf: sideChatOf,
  providerSubagent: providerSubagent,
  subagents: subagents,
  terminals: terminals,
  request: request,
  run: run,
  failedRun: failedRun,
  finishedMs: finishedMs,
  quiet: quiet,
  backgroundWake: backgroundWake,
  autoSettleOff: autoSettleOff,
);

BridgeThreadPlacement placementOf({
  bool pinned = false,
  String? pinOrderKey,
  int? createdMs,
  int? inboxMs,
  int? sentMs,
  bool working = false,
  int? workingSinceMs,
  bool settled = false,
  int? settledMs,
  int? snoozedUntilMs,
  bool raisedHand = false,
  bool completedRun = false,
  String? activeOrderKey,
  int? raisedMs,
  int? snoozedMs,
}) => BridgeThreadPlacement(
  ordered: activeOrderKey != null,
  raisedMs: raisedMs,
  snoozedMs: snoozedMs,
  activeOrderKey: activeOrderKey ?? impliedActiveKey(inboxMs ?? createdMs ?? 0),
  pinned: pinned,
  pinOrderKey: pinOrderKey,
  createdMs: createdMs,
  inboxMs: inboxMs,
  sentMs: sentMs,
  working: working,
  workingSinceMs: workingSinceMs,
  settled: settled,
  settledMs: settledMs,
  snoozedUntilMs: snoozedUntilMs,
  raisedHand: raisedHand,
  completedRun: completedRun,
);

BridgeSnapshot snapshotOf({
  int sequence = 0,
  List<BridgeTurn> turns = const [],
  List<BridgeTranscriptItem> transcript = const [],
  List<BridgeRequest> requests = const [],
  BridgeHandoff? handoff,
  BridgeThreadTools? tools,
  List<BridgeInstructionSource> instructions = const [],
  BridgeThreadActivity activity = idleActivity,
  String? earlier,
  int? start,
}) => BridgeSnapshot(
  sequence: sequence,
  turns: turns,
  transcript: transcript,
  requests: requests,
  handoff: handoff,
  tools: tools,
  instructions: instructions,
  activity: activity,
  earlier: earlier,
  start: start,
);

BridgeEvent event(
  BridgeEventKind kind,
  int sequence, {
  int? turn,
  int? place,
  BridgeItem? item,
  String? text,
  BridgeUsage? usage,
  BridgeRequest? request,
  String? requestId,
  BridgeThreadActivity? activity,
}) => BridgeEvent(
  kind: kind,
  sequence: sequence,
  turn: turn,
  place: place,
  item: item,
  text: text,
  usage: usage,
  request: request,
  requestId: requestId,
  activity: activity,
  turns: const [],
);

BridgeEvent turnsChanged(
  int sequence,
  List<BridgeTurn> turns, {
  List<int>? order,
}) => .new(
  kind: .turnsChanged,
  sequence: sequence,
  turns: turns,
  turnOrder: order == null ? null : .fromList(order),
);

BridgeItem item(
  int id,
  BridgeItemKind kind, {
  String? tool,
  String? target,
  bool ended = false,
  bool failed = false,
  bool stopped = false,
  int? durationMs,
  List<BridgeTaskStep> steps = const [],
  String? requestId,
  String? messageId,
  BridgeSteer? steer,
  bool warning = false,
  String? routine,
  BridgeOpening opening = .none,
  BridgeHtmlRender? render,
  String? sent,
  bool declined = false,
  BridgeToolUse? used,
  BridgeChatEvent? event,
  int? atMs,
  List<BridgeAttachment> files = const [],
  List<BridgeMediaSize> sizes = const [],
  bool freshSession = false,
  BridgeMcpSignIn? mcpSignIn,
}) => BridgeItem(
  id: id,
  kind: kind,
  tool: tool,
  target: target,
  ended: ended,
  failed: failed,
  stopped: stopped,
  durationMs: durationMs,
  steps: steps,
  requestId: requestId,
  messageId: messageId,
  steer: steer,
  warning: warning,
  routine: routine,
  opening: opening,
  render: render,
  sent: sent,
  declined: declined,
  used: used,
  event: event,
  atMs: atMs,
  files: files,
  sizes: sizes,
  freshSession: freshSession,
  mcpSignIn: mcpSignIn,
);

BridgeTaskStep step(String text, BridgeStepStatus status) =>
    BridgeTaskStep(text: text, status: status);

BridgeTranscriptItem chatItem(
  BridgeItem item,
  int turn,
  String text, {
  int? place,
}) => BridgeTranscriptItem(item: item, turn: turn, text: text, place: place);

BridgeTranscriptItem userMessage(int turn, String text) =>
    chatItem(item(turn * 10 + 1, .userMessage, ended: true), turn, text);

BridgeTranscriptItem reply(int turn, String text) =>
    chatItem(item(turn * 10 + 2, .assistantMessage, ended: true), turn, text);

BridgeUsage usage(int input, int output) => BridgeUsage(
  input: input,
  output: output,
  cacheRead: 0,
  cacheWrite: 0,
  reasoning: 0,
);

BridgeTurn turnOf(
  int number, {
  BridgeTurnStatus status = .completed,
  String prompt = '',
  int files = 0,
  int added = 0,
  int removed = 0,
  bool checkpoint = true,
  BridgeRevertible? revertible = .files,
  bool repositoriesChanged = false,
  bool retryable = false,
  BridgeQueuedMessage? queued,
  int? startedMs,
  int? endedMs,
}) => BridgeTurn(
  number: number,
  status: status,
  prompt: prompt,
  startedMs: startedMs,
  endedMs: endedMs,
  files: files,
  added: added,
  removed: removed,
  checkpoint: checkpoint,
  revertible: revertible,
  repositoriesChanged: repositoriesChanged,
  retryable: retryable,
  queued: queued,
);

BridgeRequest approvalOf(
  String id, {
  String prompt = 'rm -rf build',
  List<BridgeApprovalOption> options = const [],
}) => BridgeRequest(
  id: id,
  turn: 1,
  approval: BridgeApproval(kind: 'command', prompt: prompt, options: options),
  questions: const [],
);

BridgeRequest questionsOf(String id, List<BridgeQuestion> questions) =>
    BridgeRequest(id: id, turn: 1, questions: questions);

BridgeRequest secretOf(
  String id, {
  List<BridgeSecretField> fields = const [
    BridgeSecretField(
      name: '',
      label: 'API token',
      secret: true,
      optional: false,
    ),
  ],
}) => BridgeRequest(
  id: id,
  turn: 1,
  questions: const [],
  secret: BridgeSecretRequest(
    label: 'API token',
    reason: 'To call the API',
    file: false,
    fields: fields,
  ),
);

BridgeQuestion questionOf(
  String id,
  String question, {
  List<String> options = const [],
  bool multiSelect = false,
}) => BridgeQuestion(
  id: id,
  header: id,
  question: question,
  options: options,
  descriptions: [for (final _ in options) ''],
  multiSelect: multiSelect,
  custom: true,
);

BridgeStatistics statisticsOf({int turns = 0}) => BridgeStatistics(
  turns: turns,
  input: 0,
  output: 0,
  workingMs: 0,
  failed: 0,
);

BridgeFileChange fileOf(
  String path, {
  BridgeChangeStatus status = .modified,
  int added = 1,
  int removed = 0,
}) => BridgeFileChange(
  path: path,
  shown: path,
  status: status,
  added: added,
  removed: removed,
);

BridgeGitStatus gitStatusOf({
  bool repository = true,
  String? branch = 'main',
  bool defaultBranch = true,
  bool remote = true,
  String? provider = 'github',
  List<BridgeFileChange> changes = const [],
  int workingAdded = 0,
  int workingRemoved = 0,
  String? branchBase,
  int branchAdded = 0,
  int branchRemoved = 0,
  bool upstream = true,
  int ahead = 0,
  int behind = 0,
  int? aheadOfDefault,
  BranchPullRequest? pullRequest,
}) => BridgeGitStatus(
  repository: repository,
  branch: branch,
  defaultBranch: defaultBranch,
  remote: remote,
  provider: provider,
  changes: changes,
  workingAdded: workingAdded,
  workingRemoved: workingRemoved,
  branchBase: branchBase,
  branchAdded: branchAdded,
  branchRemoved: branchRemoved,
  upstream: upstream,
  ahead: ahead,
  behind: behind,
  aheadOfDefault: aheadOfDefault,
  pullRequest: pullRequest,
);

BranchPullRequest pullRequestOf() => BranchPullRequest(
  number: 7,
  title: 'Add a feature',
  url: 'https://github.com/o/r/pull/7',
  state: 'open',
  draft: false,
  base: 'main',
);

BridgeRef refOf(
  String name, {
  String? remote,
  bool current = false,
  bool isDefault = false,
  String? worktree,
}) => BridgeRef(
  name: name,
  shown: name,
  remote: remote,
  current: current,
  default_: isDefault,
  worktree: worktree,
);

BridgeGitProgress progressOf(
  BridgeGitProgressKind kind,
  String text, {
  String? description,
  String? pullRequest,
}) => BridgeGitProgress(
  kind: kind,
  text: text,
  description: description,
  pullRequest: pullRequest,
);

BridgeLineage lineageOf({
  List<BridgeLineageRow> rows = const [],
  List<BridgeSubagent> subagents = const [],
}) => BridgeLineage(
  rows: rows,
  running: 0,
  sideChatsRunning: 0,
  canDisconnect: false,
  mergeReady: false,
  canMerge: false,
  subagents: subagents,
);

PullRequestAbilities abilitiesOf({
  bool edit = false,
  bool? maintainerEdits,
  bool? label,
  bool? requestReviewers,
  bool searchReviewers = false,
  bool react = false,
  bool comment = true,
  List<String> verdicts = const ['comment', 'approve', 'request-changes'],
  bool approvalAdvisory = false,
  int workflowApprovals = 0,
  bool stacks = false,
  bool stackAutoMerge = false,
  bool stackRebase = false,
  bool artifacts = false,
  List<String> denied = const [],
}) => PullRequestAbilities(
  actions: const [],
  denied: denied,
  editComment: false,
  inlineComment: false,
  rangeComment: false,
  reply: false,
  resolve: false,
  updateMethods: const [],
  edit: edit,
  maintainerEdits: maintainerEdits,
  label: label,
  requestReviewers: requestReviewers,
  searchReviewers: searchReviewers,
  react: react,
  comment: comment,
  verdicts: verdicts,
  approvalAdvisory: approvalAdvisory,
  workflowApprovals: workflowApprovals,
  stacks: stacks,
  stackActions: stacks,
  stackAutoMerge: stackAutoMerge,
  stackRebase: stackRebase,
  artifacts: artifacts,
);

BridgeFilePatch _patchOf(String? patch, {required bool cut}) =>
    .new(lines: CoreLibrary.instance.linesOf(patch ?? '').lines, cut: cut);

BridgePullRequestFile pullFileOf(String path, [String? patch]) {
  final (:lines, :withoutSpaces) = CoreLibrary.instance.linesOf(
    patch ?? '@@ -0,0 +1 @@\n+line of $path\n',
  );
  int count(DiffKind kind) =>
      DiffLines(lines).where((line) => line.kind == kind).length;
  return .new(
    file: .new(
      path: path,
      shown: path,
      status: .modified,
      added: count(.added),
      removed: count(.removed),
    ),
    lines: lines,
    withoutSpaces: withoutSpaces,
  );
}

BridgePullRequestDetail pullRequestDetailOf({
  int number = 7,
  String title = 'Add a feature',
  String? action,
  String state = 'open',
  bool draft = false,
  List<String> actions = const [],
  List<String> updateMethods = const [],
  int? behindBy,
  String? viewedFiles,
  bool inlineComment = true,
  bool rangeComment = true,
  List<String> mergeMethods = const ['squash'],
  String? defaultMergeMethod,
  bool? autoMerge,
  String? autoMergeMethod,
  String? checksState,
  bool editComment = false,
  List<PullRequestCheck> checks = const [],
  String body = '',
  String base = 'main',
  bool conflicting = false,
  String headSha = 'abc1234',
  String? author,
  String? viewer,
  List<String>? reviewers,
  List<PullRequestLabel>? labels,
  String? reviewDecision,
  PullRequestAbilities? can,
}) => BridgePullRequestDetail(
  author: author,
  viewer: viewer,
  reviewers: reviewers,
  labels: labels,
  reviewDecision: reviewDecision,
  can: can,
  number: number,
  title: title,
  body: body,
  url: 'https://github.com/o/r/pull/$number',
  state: state,
  draft: draft,
  base: base,
  head: 'feature',
  conflicting: conflicting,
  files: 1,
  added: 1,
  removed: 0,
  checks: checks,
  checksState: checksState ?? (checks.isEmpty ? 'none' : 'failing'),
  checksSummary: '',
  action: action,
  mergeMethod: 'squash',
  mergeMethods: mergeMethods,
  defaultMergeMethod: defaultMergeMethod,
  autoMerge: autoMerge,
  autoMergeMethod: autoMergeMethod,
  headSha: headSha,
  editComment: editComment,
  fixPrompt: 'Fix the checks',
  resolvePrompt: 'Resolve the conflicts',
  actions: actions,
  updateMethods: updateMethods,
  behindBy: behindBy,
  viewedFiles: viewedFiles,
  inlineComment: inlineComment,
  rangeComment: rangeComment,
  reply: true,
  resolve: true,
);

Uint32List plainMarkdownTasks(String text) => .fromList([
  for (final marker in RegExp(
    r'^[ \t]*[-*+][ \t]+(\[)[ xX]\]',
    multiLine: true,
  ).allMatches(text))
    marker.end - 3,
]);

List<BridgePasted> plainMarkdown(String text, bool ours) {
  final pasted = <BridgePasted>[];
  final code = <String>[];
  var fenced = false;
  var language = '';
  final table = <String>[];
  void flushTable() {
    if (table.isEmpty) return;
    pasted.add(
      BridgePasted(
        kind: .table,
        paragraph: BridgeParagraph(
          indent: 0,
          id: '',
          style: .paragraph,
          runs: const [],
        ),
        language: '',
        text: table.join('\n'),
      ),
    );
    table.clear();
  }

  void flushCode({required bool closed}) {
    pasted.add(
      BridgePasted(
        kind: .code,
        paragraph: BridgeParagraph(
          indent: 0,
          id: '',
          style: .paragraph,
          runs: const [],
        ),
        language: language,
        text: code.join('\n'),
        closed: closed,
      ),
    );
    code.clear();
  }

  BridgePasted line(String text, BridgeTextStyle style) => BridgePasted(
    kind: .paragraph,
    paragraph: BridgeParagraph(
      indent: 0,
      id: '',
      style: style,
      runs: [BridgeRun(text: text, marks: const [])],
    ),
    language: '',
    text: '',
  );
  for (final text in text.split('\n')) {
    if (text.startsWith('|')) {
      if (!text.contains('---')) {
        table.add(
          [
            for (final cell in text.split('|').skip(1).toList()..removeLast())
              cell.trim(),
          ].join('\t'),
        );
      }
      continue;
    }
    flushTable();
    if (text.startsWith('```')) {
      if (fenced) flushCode(closed: true);
      if (!fenced) language = text.substring(3).trim();
      fenced = !fenced;
    } else if (fenced) {
      code.add(text);
    } else if (text.startsWith('- [ ] ') || text.startsWith('- [x] ')) {
      pasted.add(line(text.substring(6), text[3] == 'x' ? .done : .todo));
    } else if (text.startsWith('- ')) {
      pasted.add(line(text.substring(2), .bullet));
    } else if (RegExp(r'^\[(.+)\]\((\S+)\)$').firstMatch(text)
        case final link?) {
      pasted.add(
        BridgePasted(
          kind: .paragraph,
          paragraph: BridgeParagraph(
            indent: 0,
            id: '',
            style: .paragraph,
            runs: [
              BridgeRun(
                text: link[1]!,
                marks: [BridgeMark(kind: .link, url: link[2])],
              ),
            ],
          ),
          language: '',
          text: '',
        ),
      );
    } else if (text.trim().isNotEmpty) {
      pasted.add(line(text, .paragraph));
    }
  }
  if (fenced) flushCode(closed: false);
  flushTable();
  return pasted;
}

String impliedActiveKey(int ms) {
  const width = 10;
  var value = 141167095653375 - ms.clamp(0, 141167095653375);
  final digits = List.filled(width, 'a');
  for (var index = width - 1; index >= 0; index--) {
    digits[index] = String.fromCharCode(97 + value % 26);
    value ~/= 26;
  }
  return '0${digits.join()}n';
}

UsagePeriod usagePeriodOf(int days) {
  final now = DateTime.now();
  String day(DateTime at) => DateFormat('yyyy-MM-dd', 'en_US').format(at);
  final until = now.toUtc();
  final since = until.subtract(const Duration(hours: 24));
  return UsagePeriod(
    sinceDay: day(
      days <= 1
          ? since.toLocal()
          : DateTime(now.year, now.month, now.day - (days - 1)),
    ),
    untilDay: day(now),
    timeZone: 'Europe/Vienna',
    sinceTime: days <= 1 ? since.toIso8601String() : null,
    untilTime: days <= 1 ? until.toIso8601String() : null,
  );
}

int daysOf(UsagePeriod period) => period.sinceTime != null
    ? 1
    : DateTime.parse('${period.untilDay}T00:00:00Z')
              .difference(DateTime.parse('${period.sinceDay}T00:00:00Z'))
              .inDays +
          1;

BridgeServerBrowserTab browserTabOf(
  String tab, {
  String? url,
  String? title,
  BridgeServerBrowserTabState state = .ready,
  bool agent = false,
  String? reveal,
  bool revealForce = false,
  bool hidden = false,
  BridgeBrowserViewport? viewport,
  String? colorScheme,
  double? zoomFactor,
  bool canGoBack = false,
  bool canGoForward = false,
  int? failureCode,
  String? failure,
  BridgeBrowserDownload? download,
  String? opener,
}) => BridgeServerBrowserTab(
  tab: tab,
  url: url,
  title: title,
  state: state,
  failureCode: failureCode,
  failure: failure,
  download: download,
  opener: opener,
  canGoBack: canGoBack,
  canGoForward: canGoForward,
  agent: agent,
  reveal: reveal,
  revealForce: revealForce,
  hidden: hidden,
  viewport: viewport,
  colorScheme: colorScheme,
  zoomFactor: zoomFactor,
);

BridgeToolApproval toolApprovalOf(
  String tool, {
  String project = 'acme-api',
  String provider = 'Codex',
}) => BridgeToolApproval(
  projectId: 'project-$project',
  instance: 'codex',
  server: 't3-code',
  tool: tool,
  project: project,
  provider: provider,
);

BridgeGitHubAccountHost accountHostOf({
  String host = 'github.com',
  String? active = 'work',
  String? defaultAccount,
  List<String> logins = const ['work', 'home'],
  List<BridgeBrokenAccount> broken = const [],
  String? environmentVariable,
  List<BridgeAccountOverride> overrides = const [],
  List<BridgeAccountCandidate> candidates = const [
    BridgeAccountCandidate(kind: .owner, name: 'acme', account: 'home'),
    BridgeAccountCandidate(
      kind: .repository,
      name: 'acme/api',
      account: 'home',
    ),
  ],
  List<BridgeAccountProject> projects = const [],
  bool off = false,
}) => BridgeGitHubAccountHost(
  off: off,
  projects: projects,
  host: host,
  active: active,
  defaultAccount: defaultAccount,
  logins: logins,
  broken: broken,
  environmentVariable: environmentVariable,
  overrides: overrides,
  candidates: candidates,
);

class FakeDatabase(
  final Map<String, List<List<String>>> tables, {
  final bool separateLog = false,
}) implements FileDatabase {
  final asked = <(int, int)>[];
  final gates = <(int, int), Completer<void>>{};
  var disposed = false;

  @override
  BridgeDatabaseContents contents() => BridgeDatabaseContents(
    tables: [
      for (final MapEntry(:key, :value) in tables.entries)
        BridgeDatabaseTable(name: key, rows: value.length - 1),
    ],
    separateLog: separateLog,
    size: 8192,
  );

  @override
  Future<BridgeDatabaseRows> page({
    required int table,
    required int page,
  }) async {
    asked.add((table, page));
    await gates[(table, page)]?.future;
    final [columns, ...rows] = tables.values.elementAt(table);
    if (columns.isEmpty) throw 'database-table-missing';
    return BridgeDatabaseRows(
      columns: columns,
      rows: rows.skip(page * 50).take(50).toList(),
    );
  }

  @override
  void dispose() => disposed = true;

  @override
  bool get isDisposed => disposed;
}

const _applied = BridgeApplyReport(
  revision: 1,
  blocks: [],
  newer: [],
  values: [],
);
