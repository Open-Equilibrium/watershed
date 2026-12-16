import 'dart:async';
import 'dart:math';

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
import '../rust/api/thread.dart';
import 'agent_host_set.dart';
import 'assistant_citation.dart';
import 'composer_drafts.dart';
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
part 'session_handoff.dart';
part 'session_hosts.dart';
part 'session_lifecycle.dart';
part 'session_panels.dart';
part 'session_thread.dart';

enum RunStatus { idle, running, waitingForYou }

enum NoticeLevel { info, warning, error }

typedef ThreadKey = ({String environment, String thread});

DraftKey draftOfThread(ThreadKey key) =>
    (environment: key.environment, thread: key.thread, newAgent: false);

@immutable
class Notice {
  const Notice(this.level, this.text, this.at, {this.undo, this.open});

  final NoticeLevel level;
  final String text;
  final DateTime at;
  final VoidCallback? undo;
  final VoidCallback? open;
}

const noticeLimit = 50;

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
    if (thisMac != null) {
      _agents.put(null, thisMac, null);
      unawaited(
        _agents.learnEnvironment(null, thisMac).catchError((Object _) {}),
      );
    }
    hideWhitespace.addListener(() => unawaited(thread.readChanges()));
    threadStarted.addListener(_threadStartedAnnotations);
    _permissionSetting = chatSettings?.value.newThreadPermissions;
    _modelSetting = chatSettings?.value.newThreadModel;
    _start.permissions.value = defaultPermissions;
    chatSettings?.addListener(_chatDefaultsChanged);
    agents.composing.addListener(_syncDraftKey);
  }

  late final composerDrafts = ComposerDrafts(
    upload: uploadAttachment,
    discard: discardAttachment,
  );

  void _syncDraftKey() => composerDrafts.moveTo(
    agents.composing.value
        ? newAgentDraft
        : switch (open.value) {
            final key? => draftOfThread(key),
            null => startDraft,
          },
  );

  late final _agents = AgentHostSet(() => unawaited(agents.agentChanged()));

  late final agents = AgentsState(this);

  final ProjectList projects;

  final ThreadFolders? folders;

  final ChatSettingsController? chatSettings;

  final startRoot = ValueNotifier<String?>(null);

  String hostNameOf(String? address) => _agents.nameOf(address);

  HostOpener? openHost;

  DateTime Function() clock = DateTime.now;

  final moveWaits = ValueNotifier<({String transfer, String? waitingFor})?>(
    null,
  );

  Timer? _recoveryTimer;

  final workflowDrafts = Expando<Map<String, String>>();

  String Function(String? address)? hostLabel;

  String? _startAddress;

  String? _projectAddress;

  ValueNotifier<Map<String?, String>> get hostProblems => _agents.problems;

  final sessionProblem = ValueNotifier<String?>(null);

  void Function(String? address)? onHostLost;

  String? get startAddress => _startAddress;

  BridgePermissions get defaultPermissions =>
      chatSettings?.value.newThreadPermissions ??
      (startRoot.value == null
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
      if (_current == null) _start.permissions.value = defaultPermissions;
    }
    final choice = chatSettings?.value.newThreadModel;
    if (choice != _modelSetting) {
      _modelSetting = choice;
      if (_current == null) {
        _start.model.value =
            _offeredDefault(providers.value) ?? _firstModel(providers.value);
      }
    }
  }

  String? get _startHostAddress =>
      startRoot.value == null ? null : _projectAddress;

  ThreadSession? _current;

  late ThreadSession _start = ThreadSession._(this, null, null, null);

  final open = ValueNotifier<ThreadKey?>(null);

  late final current = ValueNotifier<ThreadSession>(thread);

  ThreadSession get thread => _current ?? _start;

  HostBackend? get startHost => _agents[_startHostAddress];

  HostBackend? hostOf(String? address) => _agents[address];

  List<String?> get hostAddresses => _agents.addresses;

  final hideWhitespace = ValueNotifier(false);

  final nextBuiltIn = ValueNotifier(false);
  final notice = ValueNotifier<Notice?>(null);
  final notices = ValueNotifier<List<Notice>>(const []);

  final lastCitation = ValueNotifier<AssistantCitation?>(null);
  final ReviewDrafts reviewDrafts;

  final replyDrafts = <String, String>{};

  final annotationSend = ValueNotifier<int>(0);
  final attachPaths = ValueNotifier<List<String>>(const []);
  final mention = ValueNotifier<String?>(null);
  final statisticsOpen = ValueNotifier(false);
  final annotations = ValueNotifier<List<BridgePreviewAnnotation>>(const []);
  final _pending = <String?, List<BridgePreviewAnnotation>>{};
  final _shots = Expando<Uint8List>();

  final scrollChatTo = ValueNotifier<int?>(null);

  final recent = ValueNotifier<List<HostThread>>(const []);
  final threadDeleted = ValueNotifier<String?>(null);
  final _archived = StreamController<String>.broadcast(sync: true);
  Stream<String> get threadArchived => _archived.stream;
  final threadStarted = ValueNotifier<String?>(null);
  final startingThread = ValueNotifier(false);
  final providers = ValueNotifier<List<BridgeProvider>>(const []);
  final favorites = ValueNotifier<List<BridgeModelFavorite>>(const []);
  final snoozePresets = ValueNotifier<List<BridgeSnoozePreset>?>(null);

  final newWorktree = ValueNotifier(true);

  final base = ValueNotifier<String?>(null);

  final worktree = ValueNotifier<String?>(null);

  int _listings = 0;

  void notify(
    NoticeLevel level,
    String text, {
    VoidCallback? undo,
    VoidCallback? open,
  }) {
    final next = Notice(level, text, DateTime.now(), undo: undo, open: open);
    notice.value = next;
    final all = [...notices.value, next];
    notices.value = all.length > noticeLimit ? all.skip(1).toList() : all;
  }

  void dismissNotice() => notice.value = null;

  void _showPending() =>
      annotations.value = _pending[open.value?.thread] ?? const [];

  void addCitation(AssistantCitation cite) => lastCitation.value = cite;

  void _setPending(String? thread, List<BridgePreviewAnnotation> next) {
    if (next.isEmpty) {
      _pending.remove(thread);
    } else {
      _pending[thread] = next;
    }
    if (thread == open.value?.thread) annotations.value = next;
  }

  void _threadStartedAnnotations() {
    final id = threadStarted.value;
    final draft = _pending.remove(null);
    if (id == null || draft == null) return;
    _pending[id] = [...?_pending[id], ...draft];
    _showPending();
  }

  void removeAnnotations(List<BridgePreviewAnnotation> gone) =>
      _setPending(open.value?.thread, [
        for (final annotation in annotations.value)
          if (!gone.any((sent) => identical(sent, annotation))) annotation,
      ]);

  void restoreAnnotations(String? thread, List<BridgePreviewAnnotation> back) =>
      _setPending(thread, [...back, ...?_pending[thread]]);

  void clearNotices() {
    notice.value = null;
    notices.value = const [];
  }

  Future<void> dispose() async {
    chatSettings?.removeListener(_chatDefaultsChanged);
    _recoveryTimer?.cancel();
    unawaited(_archived.close());
    _current?.dispose();
    _start.dispose();
    _agents.closeAll();
  }
}
