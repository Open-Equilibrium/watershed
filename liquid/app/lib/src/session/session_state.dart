import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent/chat_settings.dart';
import '../format.dart';
import '../random_hex.dart';
import '../agent_hosts/agent_hosts.dart';
import 'turn_scope.dart';
import '../rust/api/agents.dart';
import '../rust/api/attachments.dart';
import '../rust/api/host_settings.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/handoff.dart';
import 'host_link.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../rust/api/thread.dart';
import '../rust/api/thread_tools.dart';
import 'agent_host_set.dart';
import 'assistant_citation.dart';
import 'composer_drafts.dart';
import 'model_favorites.dart';
import 'agents_state.dart';
import 'projects.dart';
import 'thread_folders.dart';
import 'thread_undo.dart';
import 'backend.dart';
import 'chat_items.dart';
import 'diff_state.dart';
import 'other_git_hosts.dart';
import 'git_state.dart';
import 'github_remote.dart';
import 'issue_branch.dart';
import 'recent_searches.dart';
import 'review_drafts.dart';
import 'sidebar_settings.dart';

export 'chat_items.dart';
export 'git_state.dart';
export 'sidebar_settings.dart' show ProjectPlace;

part 'session_actions.dart';
part 'session_events.dart';
part 'session_handoff.dart';
part 'session_hosts.dart';
part 'session_lifecycle.dart';
part 'session_panels.dart';
part 'session_thread.dart';
part 'session_tools.dart';

enum RunStatus { idle, running, waitingForYou }

enum NoticeLevel { info, warning, error }

typedef ThreadKey = ({String? environment, String thread});

typedef UnsentDraft = ({ThreadSession draft, DraftPreview preview});

typedef ThreadMove = ({ThreadKey from, ThreadKey? to});

DraftKey draftOfThread(ThreadKey key) =>
    (environment: key.environment, thread: key.thread, newAgent: false);

const openFailure = 'Could not open the thread';

String _newThreadId() => 'thread-${randomHex(12)}';

@immutable
class Notice {
  const Notice(
    this.level,
    this.text,
    this.at, {
    this.undo,
    this.open,
    this.openLabel,
  });

  final NoticeLevel level;
  final String text;
  final DateTime at;
  final VoidCallback? undo;
  final VoidCallback? open;
  final String? openLabel;
}

const noticeLimit = 50;

@immutable
class HostThread {
  const HostThread({
    required this.host,
    required this.address,
    required this.environment,
    required this.root,
    required this.thread,
    this.machine,
  });

  final HostBackend host;
  final String? address;
  final String environment;
  final String root;
  final BridgeThreadSummary thread;

  final String? machine;
}

class SessionState {
  SessionState(
    HostBackend? thisMac, {
    String? startsOn,
    ProjectList? projects,
    this.folders,
    ReviewDrafts? reviewDrafts,
    this.chatSettings,
    OtherGitHosts? otherGitHosts,
    SidebarSettingsController? sidebar,
  }) : projects = projects ?? ProjectList(),
       reviewDrafts = reviewDrafts ?? ReviewDrafts(),
       otherGitHosts = otherGitHosts ?? OtherGitHosts(),
       sidebar = sidebar ?? SidebarSettingsController() {
    _current = _newDraft(address: startsOn, environment: null, root: null);
    _lastDraft = _current;
    if (thisMac != null) {
      unawaited(addHost(null, thisMac).catchError((Object _) {}));
    }
    hideWhitespace.addListener(() => unawaited(thread.readChanges()));
    _permissionSetting = chatSettings?.value.newThreadPermissions;
    _modelSetting = chatSettings?.value.newThreadModel;
    chatSettings?.addListener(_chatDefaultsChanged);
    agents.composing.addListener(_syncDraftKey);
  }

  late final composerDrafts = ComposerDrafts(
    upload: uploadAttachment,
    discard: discardAttachment,
    start: draftOfThread(thread.key),
  );

  void _syncDraftKey() => composerDrafts.moveTo(
    agents.composing.value ? newAgentDraft : draftOfThread(thread.key),
  );

  late final _agents = AgentHostSet(_agentsAnnounced, _rereadThreads);

  late final agents = AgentsState(this);

  late final threadUndo = ThreadUndo(this);

  final ProjectList projects;

  final ThreadFolders? folders;

  final ChatSettingsController? chatSettings;

  final OtherGitHosts otherGitHosts;

  final SidebarSettingsController sidebar;

  final githubProjects = ValueNotifier<bool>(false);

  final _gitProjects = <String?, List<String>>{};
  late final repositoryPages = GitPages(this);
  final _gitProjectReads = <String?, int>{};

  final _drafts = <ThreadSession>[];
  final _pendingPermissions = <ThreadKey, BridgePermissions>{};

  ValueNotifier<String?> get startRoot => _startDraft.startRoot;

  String hostNameOf(String? address) => _agents.nameOf(address);

  String? machineOf(String? address) => _agents.machineOf(address);

  HostOpener? openHost;

  DateTime Function() clock = DateTime.now;

  Timer? _recoveryTimer;

  final workflowDrafts = Expando<Map<String, String>>();

  String Function(String? address)? hostLabel;

  ValueNotifier<Map<String?, String>> get hostProblems => _agents.problems;

  final sessionProblem = ValueNotifier<String?>(null);

  bool Function(String? address)? onHostLost;

  Set<String?> _reconnecting = const {};

  String? get startAddress => _startDraft.startAddress;

  BridgePermissions defaultPermissionsFor(String? root) =>
      chatSettings?.value.newThreadPermissions ??
      (root == null
          ? BridgePermissions.supervised
          : BridgePermissions.fullAccess);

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
        thread.model.value =
            _offeredDefault(thread.providers.value) ??
            _firstModel(thread.providers.value);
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

  final notice = ValueNotifier<Notice?>(null);
  final notices = ValueNotifier<List<Notice>>(const []);

  final lastCitation = ValueNotifier<AssistantCitation?>(null);
  final ReviewDrafts reviewDrafts;

  final replyDrafts = <(PullRequestPlace, String), String>{};

  final annotationSend = ValueNotifier<int>(0);
  final toolsChanged = ValueNotifier<int>(0);
  final attachPaths = ValueNotifier<List<String>>(const []);
  final statisticsOpen = ValueNotifier(false);
  final annotations = ValueNotifier<List<BridgePreviewAnnotation>>(const []);
  final _pending = <ThreadKey, List<BridgePreviewAnnotation>>{};
  final _sending = <ThreadKey, Object>{};
  final _shots = Expando<Uint8List>();

  final scrollChatTo = ValueNotifier<int?>(null);
  final findAsked = ValueNotifier<({ThreadKey thread, String text})?>(null);
  final scrollChatToEnd = ValueNotifier<int>(0);

  final recent = ValueNotifier<List<HostThread>>(const []);
  final recentSearches = RecentSearches();
  final _moves = StreamController<ThreadMove>.broadcast(sync: true);
  Stream<ThreadMove> get threadMoves => _moves.stream;
  final snoozePresets = ValueNotifier<List<BridgeSnoozePreset>?>(null);

  int _listings = 0;
  int _threadReads = 0;
  final _threadLists =
      <String?, ({int read, String? environment, List<HostThread> threads})>{};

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
      DateTime.now(),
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
    chatSettings?.removeListener(_chatDefaultsChanged);
    _recoveryTimer?.cancel();
    unawaited(_moves.close());
    _current.leave();
    repositoryPages.close();
    _agents.closeAll();
  }
}
