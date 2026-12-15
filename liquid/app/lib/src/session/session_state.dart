import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent/chat_settings.dart';
import '../agent_hosts/agent_hosts.dart';
import '../diff/turn_scope.dart';
import '../rust/api/attachments.dart';
import '../rust/api/host_settings.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/handoff.dart';
import 'host_link.dart';
import '../rust/api/session.dart';
import '../rust/api/skills.dart';
import '../rust/api/thread.dart';
import 'agent_host_set.dart';
import 'assistant_citation.dart';
import 'model_favorites.dart';
import 'agents_state.dart';
import 'projects.dart';
import 'task_tree.dart';
import 'thread_folders.dart';
import 'backend.dart';
import 'chat_items.dart';
import 'diff_state.dart';
import 'git_state.dart';
import 'review_drafts.dart';

export 'chat_items.dart';
export 'git_state.dart';

part 'session_actions.dart';
part 'session_events.dart';
part 'session_hosts.dart';
part 'session_lifecycle.dart';
part 'session_handoff.dart';
part 'session_panels.dart';

enum RunStatus { idle, running, waitingForYou }

enum NoticeLevel { info, warning, error }

@immutable
class Notice {
  const Notice(
    this.level,
    this.text,
    this.at, {
    this.undo,
    this.open,
    this.review,
  });

  final NoticeLevel level;
  final String text;
  final DateTime at;
  final VoidCallback? undo;
  final VoidCallback? open;
  final VoidCallback? review;
}

const noticeLimit = 50;

typedef SkillsOffer = (BridgeSkillsOffer, Future<void> Function());

@immutable
class HostThread {
  const HostThread({
    required this.address,
    required this.root,
    required this.thread,
    this.machine,
  });

  final String? address;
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
  }) : _startAddress = startsOn,
       projects = projects ?? ProjectList(),
       reviewDrafts = reviewDrafts ?? ReviewDrafts() {
    if (thisMac != null) _agents.put(null, thisMac, null);
    diff.hideWhitespace.addListener(() => unawaited(readChanges()));
    threadStarted.addListener(_threadStartedAnnotations);
    chatSettings?.addListener(_chatDefaultsChanged);
  }

  final _agents = AgentHostSet();

  late final agents = AgentsState(this);

  final lastVisit = ValueNotifier<int?>(null);

  final ProjectList projects;

  final ThreadFolders? folders;

  final ChatSettingsController? chatSettings;

  final startRoot = ValueNotifier<String?>(null);

  String hostNameOf(String? address) => _agents.nameOf(address);
  String? machineOf(String? address) => _agents.machineOf(address);

  HostOpener? openHost;

  DateTime Function() clock = DateTime.now;

  final moveWaits = ValueNotifier<({String transfer, String? waitingFor})?>(
    null,
  );

  Timer? _recoveryTimer;

  final handoff = ValueNotifier<BridgeHandoff?>(null);

  final workflowDrafts = Expando<Map<String, String>>();

  String Function(String? address)? hostLabel;

  List<ItemView> _prefix = const [];
  String? _startAddress;

  String? _projectAddress;
  SessionBackend? _session;
  String? _sessionAddress;
  StreamSubscription<BridgeEvent>? _subscription;

  ValueNotifier<Map<String?, String>> get hostProblems => _agents.problems;

  final sessionProblem = ValueNotifier<String?>(null);

  void Function(String? address)? onHostLost;

  bool _sessionLost = false;

  String? get startAddress => _startAddress;

  BridgePermissions get defaultPermissions =>
      chatSettings?.value.newThreadPermissions ??
      (startRoot.value == null
          ? BridgePermissions.supervised
          : BridgePermissions.fullAccess);

  BridgeModelChoice? get defaultModel => chatSettings?.value.newThreadModel;

  BridgeModelChoice? _offeredDefault(List<BridgeProvider> offered) {
    final choice = defaultModel;
    return choice != null &&
            offered.any((provider) => provider.instance == choice.instance)
        ? choice
        : null;
  }

  void _chatDefaultsChanged() {
    if (_session != null) return;
    permissions.value = defaultPermissions;
    if (_offeredDefault(providers.value) case final choice?) {
      model.value = choice;
    }
  }

  String? get _startHostAddress =>
      startRoot.value == null ? null : _projectAddress;

  String? get sessionAddress => _sessionAddress;
  String? get sessionRoot => _sessionRoot;
  String? _sessionRoot;

  final _follows = <StreamSubscription<dynamic>>[];

  int _generation = 0;

  int _switchRequests = 0;

  int get navigations => _switchRequests;

  SessionBackend? get session => _session;

  HostBackend? get startHost => _agents[_startHostAddress];

  HostBackend? hostOf(String? address) => _agents[address];

  List<String?> get hostAddresses => _agents.addresses;

  final status = ValueNotifier(RunStatus.idle);
  final items = ValueNotifier<List<ItemView>>(const []);
  final readingChat = ValueNotifier(false);

  final request = ValueNotifier<BridgeRequest?>(null);
  final requests = ValueNotifier<List<BridgeRequest>>(const []);
  final sessionTitle = ValueNotifier<String?>(null);
  final renaming = ValueNotifier<bool>(false);
  final nextBuiltIn = ValueNotifier(false);
  final sessionBuiltIn = ValueNotifier(false);

  final draft = ValueNotifier<String?>(null);
  final _pending = <String?, List<BridgePreviewAnnotation>>{};
  final _shots = Expando<Uint8List>();
  final annotations = ValueNotifier<List<BridgePreviewAnnotation>>(const []);
  final _citations = <String?, List<AssistantCitation>>{};
  final citations = ValueNotifier<List<AssistantCitation>>(const []);
  final lastCitation = ValueNotifier<AssistantCitation?>(null);
  final ReviewDrafts reviewDrafts;

  final replyDrafts = <String, String>{};

  final annotationSend = ValueNotifier<int>(0);
  final attachPaths = ValueNotifier<List<String>>(const []);
  final runningInstances = ValueNotifier<List<RunningInstance>>(const []);
  final mention = ValueNotifier<String?>(null);
  final notice = ValueNotifier<Notice?>(null);
  final notices = ValueNotifier<List<Notice>>(const []);
  final skillsOffer = ValueNotifier<SkillsOffer?>(null);
  final totals = ValueNotifier(const SessionTotals());

  final queued = ValueNotifier<List<BridgeTurn>>(const []);
  final savingQueued = ValueNotifier<Set<int>>(const {});
  final turns = ValueNotifier<List<BridgeTurn>>(const []);
  final statistics = ValueNotifier<BridgeStatistics?>(null);

  final statisticsProblem = ValueNotifier<({String title, String text})?>(null);
  final contextWindow = ValueNotifier<BridgeContext?>(null);
  final statisticsOpen = ValueNotifier(false);

  final servers = ValueNotifier<List<BridgeLocalServer>>(const []);
  final repositories = ValueNotifier<List<BridgeRepository>>(const []);
  final projectScripts = ValueNotifier<List<BridgeProjectScript>>(const []);
  final automations = ValueNotifier<List<BridgeAutomation>>(const []);
  final lineage = ValueNotifier<BridgeLineage?>(null);
  final limits = ValueNotifier<BridgeUsageLimits?>(null);
  final hostName = ValueNotifier<String?>(null);

  final scrollChatTo = ValueNotifier<int?>(null);

  final recent = ValueNotifier<List<HostThread>>(const []);
  final threadDeleted = ValueNotifier<String?>(null);
  final _archived = StreamController<String>.broadcast(sync: true);
  Stream<String> get threadArchived => _archived.stream;
  final threadStarted = ValueNotifier<String?>(null);
  final threadId = ValueNotifier<String?>(null);
  final providers = ValueNotifier<List<BridgeProvider>>(const []);
  final favorites = ValueNotifier<List<BridgeModelFavorite>>(const []);
  final snoozePresets = ValueNotifier<List<BridgeSnoozePreset>?>(null);

  final model = ValueNotifier<BridgeModelChoice?>(null);
  final permissions = ValueNotifier(BridgePermissions.supervised);

  final newWorktree = ValueNotifier(true);

  final base = ValueNotifier<String?>(null);

  final worktree = ValueNotifier<String?>(null);

  late final git = ValueNotifier<GitState>(_gitFor(const NoCheckout()));

  GitState _gitFor(GitBackend backend) {
    final state = GitState(
      backend,
      onError: (title, message) =>
          notify(NoticeLevel.error, '$title: $message'),
    );
    state.status.addListener(() {
      final scope = diff.scope.value;
      if (scope is UncommittedChanges || scope is BranchChanges) {
        unawaited(readChanges());
      }
    });
    return state;
  }

  int _listings = 0;

  final Map<int, ItemView> _byId = {};
  final Map<String, BridgeRequest> _requests = {};
  int _sequence = 0;

  final diff = DiffState();

  void notify(
    NoticeLevel level,
    String text, {
    VoidCallback? undo,
    VoidCallback? open,
    VoidCallback? review,
  }) {
    final next = Notice(
      level,
      text,
      DateTime.now(),
      undo: undo,
      open: open,
      review: review,
    );
    notice.value = next;
    final all = [...notices.value, next];
    notices.value = all.length > noticeLimit ? all.skip(1).toList() : all;
  }

  void dismissNotice() => notice.value = null;

  void _showPending() {
    annotations.value = _pending[_session?.id] ?? const [];
    citations.value = _citations[_session?.id] ?? const [];
  }

  void setCitations(List<AssistantCitation> next) {
    if (next.isEmpty) {
      _citations.remove(_session?.id);
    } else {
      _citations[_session?.id] = next;
    }
    citations.value = next;
  }

  void addCitation(AssistantCitation cite) {
    setCitations([...citations.value, cite]);
    lastCitation.value = cite;
  }

  void restoreCitations(String? thread, List<AssistantCitation> cited) {
    _citations[thread] = [...cited, ...?_citations[thread]];
    if (thread == _session?.id) citations.value = _citations[thread]!;
  }

  void _setPending(String? thread, List<BridgePreviewAnnotation> next) {
    if (next.isEmpty) {
      _pending.remove(thread);
    } else {
      _pending[thread] = next;
    }
    if (thread == _session?.id) annotations.value = next;
  }

  void _threadStartedAnnotations() {
    final id = threadStarted.value;
    final draft = _pending.remove(null);
    final cited = _citations.remove(null);
    if (id == null || (draft == null && cited == null)) return;
    if (draft != null) _pending[id] = [...?_pending[id], ...draft];
    if (cited != null) _citations[id] = [...?_citations[id], ...cited];
    _showPending();
  }

  void removeAnnotations(List<BridgePreviewAnnotation> gone) =>
      _setPending(_session?.id, [
        for (final annotation in annotations.value)
          if (!gone.any((sent) => identical(sent, annotation))) annotation,
      ]);

  void restoreAnnotations(String? thread, List<BridgePreviewAnnotation> back) =>
      _setPending(thread, [...back, ...?_pending[thread]]);

  void hideSkillsNotice() {
    if (notice.value?.review == null) return;
    notice.value = null;
    notices.value = [
      for (final item in notices.value)
        if (item.review == null) item,
    ];
  }

  void clearNotices() {
    notice.value = null;
    notices.value = const [];
  }

  int _applied = 0;
  int _confirmed = 0;
  int _turnReads = 0;
  int _reloads = 0;
  List<BridgeEvent>? _held;

  int? _confirmingFor;

  Future<void> dispose() async {
    chatSettings?.removeListener(_chatDefaultsChanged);
    _recoveryTimer?.cancel();
    unawaited(_archived.close());
    await _detach();
    git.value.dispose();
    _agents.closeAll();
  }
}
