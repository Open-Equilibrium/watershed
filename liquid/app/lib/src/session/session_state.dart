import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../agent/chat_settings.dart';
import '../agent_hosts/agent_hosts.dart';
import '../format.dart';
import '../pasted_keys/pasted_keys.dart';
import '../random_hex.dart';
import '../rust/api/agents.dart';
import '../rust/api/attachments.dart';
import '../rust/api/command_output.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/handoff.dart';
import '../rust/api/linked_thread.dart';
import '../rust/api/host_settings.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../rust/api/thread.dart';
import '../rust/api/thread_tools.dart';
import '../rust/api/usage.dart';
import '../rust/third_party/meta_harness_core.dart';
import 'agent_host_set.dart';
import 'agents_state.dart';
import 'assistant_citation.dart';
import 'backend.dart';
import 'chat_items.dart';
import 'chat_log.dart';
import 'composer_drafts.dart';
import 'composer_menu.dart';
import 'diff_state.dart';
import 'git_state.dart';
import 'github_remote.dart';
import 'host_answers.dart';
import 'host_link.dart';
import 'host_notices.dart';
import 'host_pins.dart';
import 'issue_branch.dart';
import 'model_favorites.dart';
import 'model_names.dart';
import 'other_git_hosts.dart';
import 'panel_memory.dart';
import 'private_text.dart';
import 'projects.dart';
import 'prompt_stash.dart';
import 'recent_searches.dart';
import 'reads.dart';
import 'review_drafts.dart';
import 'sidebar_settings.dart';
import 'thread_folders.dart';
import 'thread_undo.dart';
import 'turn_scope.dart';
import 'unfinished_moves.dart';

export 'chat_items.dart';
export 'git_state.dart';
export 'sidebar_settings.dart' show ProjectPlace;

part 'earlier_items.dart';
part 'linked_thread.dart';
part 'multi_model.dart';
part 'session_actions.dart';
part 'session_ending.dart';
part 'session_events.dart';
part 'session_handoff.dart';
part 'session_hosts.dart';
part 'session_lifecycle.dart';
part 'session_panels.dart';
part 'session_pasted_keys.dart';
part 'session_thread.dart';
part 'session_tools.dart';
part 'side_chats.dart';

enum RunStatus() {
  idle,
  running,
  waitingForYou,
}

enum NoticeLevel() {
  info,
  warning,
  error,
}

typedef ThreadKey = ({String? environment, String thread});

typedef FoundNear = ({String before, String after, bool fromPerson});

typedef MessageAsked = ({ThreadKey thread, String message});

typedef TaskAsked = ({String? address, String task});

typedef FindAsked = ({ThreadKey thread, String text, FoundNear? near});

typedef UnsentDraft = ({ThreadSession draft, DraftPreview preview});

typedef ThreadMove = ({ThreadKey from, ThreadKey? to});

DraftKey draftOfThread(ThreadKey key) =>
    (environment: key.environment, thread: key.thread, newAgent: false);

const openFailure = 'Could not open the thread';

String newThreadId() => 'thread-${randomHex(12)}';

typedef Working = ({String text, VoidCallback? cancel});

@immutable
class const Notice(
  final NoticeLevel level,
  final String text,
  final DateTime at, {
  final VoidCallback? undo,
  final VoidCallback? open,
  final String? openLabel,
});

typedef UsageAccessChange = ({
  String? host,
  String? environment,
  String instance,
});

@immutable
class const ModelStandIn({
  required final BridgeModelChoice wanted,
  required final String provider,
  final int? resetsMs,
});

const noticeLimit = 50;

@immutable
class const HostThread({
  required final HostBackend host,
  required final String? address,
  required final String environment,
  required final String root,
  required final BridgeThreadSummary thread,
  final String? machine,
});

class SessionState {
  SessionState(
    HostBackend? thisMac, {
    String? startsOn,
    ProjectList? projects,
    this.folders,
    PrivateText? privateText,
    this.chatSettings,
    OtherGitHosts? otherGitHosts,
    SidebarSettingsController? sidebar,
  }) : projects = projects ?? ProjectList(),
       reviewDrafts = privateText?.comments ?? ReviewDrafts(),
       stash = privateText?.stash ?? PromptStash(),
       recentSearches = privateText?.searches ?? RecentSearches(),
       panelMemory = privateText?.panels ?? PanelMemory(),
       otherGitHosts = otherGitHosts ?? OtherGitHosts(),
       sidebar = sidebar ?? SidebarSettingsController(),
       main = null {
    _current = _newDraft(address: startsOn, environment: null, root: null);
    _start();
    if (thisMac != null) {
      unawaited(addHost(null, thisMac).catchError((Object _) {}));
    }
  }

  SessionState.beside(SessionState shown)
    : main = shown,
      projects = shown.projects,
      folders = shown.folders,
      reviewDrafts = shown.reviewDrafts,
      stash = shown.stash,
      recentSearches = shown.recentSearches,
      panelMemory = shown.panelMemory,
      chatSettings = shown.chatSettings,
      otherGitHosts = shown.otherGitHosts,
      sidebar = shown.sidebar,
      openHost = shown.openHost,
      hostLabel = shown.hostLabel,
      openProvider = shown.openProvider,
      clock = shown.clock {
    final root = shown.startRoot.value;
    _current = _newDraft(
      address: shown.startAddress,
      environment: shown._startDraft.startEnvironment,
      root: root,
    );
    _current.permissions.value = defaultPermissionsFor(root);
    shown._beside.add(this);
    _start();
    composerDrafts;
  }

  final SessionState? main;

  final _beside = <SessionState>{};

  List<SessionState> get together => [this, ..._beside];

  List<ThreadSession> viewsOf(ThreadSession thread) => [
    thread,
    for (final SessionState(thread: other) in (main ?? this).together)
      if (!identical(other, thread) && !other.draft && other.key == thread.key)
        other,
  ];

  VoidCallback? showThread;

  VoidCallback? revealThread;
  SideChats? sideChats;
  final startingSideChats = ValueNotifier(const <String>{});
  ValueChanged<ThreadKey>? leaving;

  void _start() {
    _lastDraft = _current;
    hideWhitespace.addListener(() => unawaited(thread.readChanges()));
    _permissionSetting = chatSettings?.value.newThreadPermissions;
    _modelSetting = chatSettings?.value.newThreadModel;
    chatSettings?.addListener(_chatDefaultsChanged);
    agents.composing.addListener(_syncDraftKey);
  }

  late final ComposerDrafts composerDrafts = ComposerDrafts(
    upload: uploadAttachment,
    discard: discardAttachment,
    resizeImages: () => chatSettings?.value.resizeImages ?? true,
    start: draftOfThread(thread.key),
    beside: main?.composerDrafts,
  );

  void _syncDraftKey() => composerDrafts.moveTo(
    agents.composing.value ? newAgentDraft : draftOfThread(thread.key),
  );

  late final ValueNotifier<Set<String>> dismissedProblems =
      main?.dismissedProblems ?? ValueNotifier(const {});

  late final AgentHostSet _agents =
      main?._agents ?? AgentHostSet(_agentsAnnounced, _rereadThreads);

  late final agents = AgentsState(this);

  late final threadUndo = ThreadUndo(this);

  final ProjectList projects;

  final ThreadFolders? folders;

  final ChatSettingsController? chatSettings;

  final OtherGitHosts otherGitHosts;

  final SidebarSettingsController sidebar;

  late final ValueNotifier<bool> githubProjects =
      main?.githubProjects ?? ValueNotifier(false);

  late final Map<String?, List<String>> _gitProjects = main?._gitProjects ?? {};
  late final repositoryPages = GitPages(this);
  late final Map<String?, int> _gitProjectReads = main?._gitProjectReads ?? {};

  final _drafts = <ThreadSession>[];
  late final Map<ThreadKey, Map<SessionState, BridgePermissions>>
  _permissionPicks = main?._permissionPicks ?? {};

  ValueNotifier<String?> get startRoot => _startDraft.startRoot;

  String hostNameOf(String? address) => _agents.nameOf(address);

  String? machineOf(String? address) => _agents.machineOf(address);

  HostOpener? openHost;

  DateTime Function() clock = DateTime.now;

  Timer? _recoveryTimer;

  final workflowDrafts =
      Expando<Map<String, ({String text, String? baseline})>>();

  String Function(String? address)? hostLabel;

  void Function(String? address, String instance)? openProvider;

  late final ValueNotifier<int> providerChanges =
      main?.providerChanges ?? ValueNotifier(0);

  void providersChanged() {
    providerChanges.value++;
    unawaited((main ?? this)._readStart());
  }

  ValueNotifier<Map<String?, String>> get hostProblems => _agents.problems;

  HostNotices get hostNotices => _agents.notices;

  HostPins get hostPins => _agents.pins;

  UnfinishedMoves get unfinishedMoves => _agents.unfinishedMoves;

  final sessionProblem = ValueNotifier<String?>(null);

  bool Function(String? address)? onHostLost;

  Set<String?> _reconnecting = const {};

  String? get startAddress => _startDraft.startAddress;

  BridgePermissions defaultPermissionsFor(String? root) =>
      chatSettings?.value.newThreadPermissions ??
      (root == null ? .supervised : .fullAccess);

  BridgeModelChoice? get defaultModel => chatSettings?.value.newThreadModel;

  BridgePermissions? _permissionSetting;
  BridgeModelChoice? _modelSetting;

  BridgeModelChoice? _offeredDefault(List<BridgeProvider> offered) {
    final choice = defaultModel;
    return choice != null &&
            offered.any(
              (provider) =>
                  provider.available &&
                  provider.instance == choice.instance &&
                  provider.models.any((model) => model.id == choice.model),
            )
        ? choice
        : null;
  }

  BridgeModelChoice? startModel(List<BridgeProvider> offered) =>
      _offeredDefault(offered) ?? _firstModel(offered);

  void _chatDefaultsChanged() {
    final setting = chatSettings?.value.newThreadPermissions;
    if (setting != _permissionSetting) {
      _permissionSetting = setting;
      if (thread.draft) {
        thread.permissions.value = defaultPermissionsFor(
          thread.startRoot.value,
        );
      }
    }
    final choice = chatSettings?.value.newThreadModel;
    if (choice != _modelSetting) {
      _modelSetting = choice;
      if (thread.draft) {
        thread._startWith(startModel(thread.providers.value));
        if (thread.viewHost case final host?) {
          unawaited(_standIn(thread, host));
        }
      }
    }
  }

  late ThreadSession _current;

  late ThreadSession _lastDraft;

  ThreadSession get _startDraft => thread.draft ? thread : _lastDraft;

  late final open = ValueNotifier<ThreadKey>(thread.key);

  late final current = ValueNotifier<ThreadSession>(thread);

  ThreadSession get thread => _current;

  String? get startHostAddress => _startDraft.startHostAddress;

  HostBackend? get startHost => _agents[startHostAddress];

  HostBackend? hostOf(String? address, [String? environment]) =>
      _agents.at(address, environment);

  HostBackend liveHost(
    String? address,
    String? environment, [
    String advice = '',
  ]) =>
      hostOf(address, environment) ??
      (throw StateError(
        answers(address)
            ? 'Another agent host answers at this address now.$advice'
            : _unanswered(address),
      ));

  List<String?> get hostAddresses => _agents.addresses;

  final hideWhitespace = ValueNotifier(false);

  late final ValueNotifier<Notice?> notice =
      main?.notice ?? ValueNotifier(null);
  late final ValueNotifier<List<Notice>> notices =
      main?.notices ?? ValueNotifier(const []);

  final lastCitation = ValueNotifier<AssistantCitation?>(null);
  final ReviewDrafts reviewDrafts;
  late final ValueNotifier<Set<String>> dismissedLinks =
      main?.dismissedLinks ?? ValueNotifier(const {});

  final PromptStash stash;

  final replyDrafts = <(PullRequestPlace, String), String>{};

  final annotationSend = ValueNotifier<int>(0);
  late final ValueNotifier<int> toolsChanged =
      main?.toolsChanged ?? ValueNotifier(0);
  final composerMenu = ValueNotifier<ComposerMenu?>(null);
  final attachPaths = ValueNotifier<List<String>>(const []);
  final statisticsOpen = ValueNotifier(false);
  final annotations = ValueNotifier<List<BridgePreviewAnnotation>>(const []);
  final _pending = <ThreadKey, List<BridgePreviewAnnotation>>{};
  final _sending = <ThreadKey, Object>{};
  final _shots = Expando<Uint8List>();
  final _startedWith = <String>{};
  Uint8List? screenshotOf(BridgePreviewAnnotation annotation) =>
      _shots[annotation];

  final scrollChatTo = ValueNotifier<int?>(null);
  final findAsked = ValueNotifier<FindAsked?>(null);
  final messageAsked = ValueNotifier<MessageAsked?>(null);
  late final ValueNotifier<TaskAsked?> taskAsked =
      main?.taskAsked ?? ValueNotifier(null);
  final scrollChatToEnd = ValueNotifier<int>(0);
  final stepChat = ValueNotifier<int?>(null);

  late final ValueNotifier<List<HostThread>> recent =
      main?.recent ?? ValueNotifier(const []);
  final RecentSearches recentSearches;
  final PanelMemory panelMemory;
  late final StreamController<ThreadMove> _moves =
      main?._moves ?? StreamController.broadcast(sync: true);
  Stream<ThreadMove> get threadMoves => _moves.stream;
  late final StreamController<UsageAccessChange> _usageAccess =
      main?._usageAccess ?? StreamController.broadcast(sync: true);
  Stream<UsageAccessChange> get usageAccessChanges => _usageAccess.stream;
  void tellUsageAccess(UsageAccessChange change) => _usageAccess.add(change);
  late final ValueNotifier<List<BridgeSnoozePreset>?> snoozePresets =
      main?.snoozePresets ?? ValueNotifier(null);
  late final ValueNotifier<int> sourceControlSaved =
      main?.sourceControlSaved ?? ValueNotifier(0);

  late final ValueNotifier<Map<(ThreadKey, String), int>> mcpSignedIn =
      main?.mcpSignedIn ?? ValueNotifier(const {});

  late final _threadLists = HostAnswers<List<HostThread>>(
    (address) => _agents[address],
  );
  late final HostAnswers<List<BridgeProviderStatus>> providerStatuses =
      main?.providerStatuses ?? HostAnswers((address) => _agents[address]);

  Notice notify(
    NoticeLevel level,
    String text, {
    VoidCallback? undo,
    VoidCallback? open,
    String? openLabel,
  }) {
    final next = Notice(
      level,
      text,
      .now(),
      undo: undo,
      open: open,
      openLabel: openLabel,
    );
    notice.value = next;
    final all = [...notices.value, next];
    notices.value = all.length > noticeLimit ? all.skip(1).toList() : all;
    return next;
  }

  void withdraw(Notice withdrawn) {
    if (identical(notice.value, withdrawn)) notice.value = null;
    notices.value = [
      for (final kept in notices.value)
        if (!identical(kept, withdrawn)) kept,
    ];
  }

  void dismissNotice() => notice.value = null;

  void _showPending() => annotations.value = _pending[thread.key] ?? const [];

  void addCitation(AssistantCitation cite) => lastCitation.value = cite;

  void _setPending(ThreadKey key, List<BridgePreviewAnnotation> next) {
    if (next.isEmpty) {
      _pending.remove(key);
    } else {
      _pending[key] = next;
    }
    _showPending();
  }

  void _moveKept(ThreadKey from, ThreadKey? to) {
    final kept = _pending.remove(from);
    final sending = _sending.remove(from);
    if (kept != null && to != null) _pending[to] = kept;
    if (sending != null && to != null) _sending[to] = sending;
    _showPending();
    _moves.add((from: from, to: to));
  }

  void clearNotices() {
    notice.value = null;
    notices.value = const [];
  }

  Future<void> dispose() async {
    if (main case final main? when !main._beside.remove(this)) return;
    chatSettings?.removeListener(_chatDefaultsChanged);
    _recoveryTimer?.cancel();
    _current.leave();
    repositoryPages.close();
    if (main != null) return composerDrafts.close();
    for (final beside in [..._beside]) {
      await beside.dispose();
    }
    unawaited(_moves.close());
    unawaited(_usageAccess.close());
    _agents.closeAll();
  }
}
