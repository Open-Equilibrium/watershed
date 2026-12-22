part of 'session_state.dart';

const newSideChat = 'Side chat';
const newSubagent = 'Subagent';

typedef SideMessage = ({
  String text,
  List<BridgeAttachment> attachments,
  List<BridgeReviewComment> reviewComments,
  List<BridgePreviewAnnotation> previewAnnotations,
  List<BridgeThreadReference> threads,
});

abstract interface class SideChats {
  void openSideChat(ThreadKey of, String thread, {bool subagent = false});
  void openLinkedThread(ThreadKey of, String environment, String thread);
  void dropSideChat(ThreadKey of, String thread);
  bool holdsSideChat(ThreadKey of, String thread);
}

extension SideChatState on SessionState {
  HostThread? _listedAt(ThreadKey key) => (main ?? this).recent.value
      .where(
        (listed) =>
            listed.thread.id == key.thread &&
            listed.environment == key.environment,
      )
      .firstOrNull;

  bool _openBeside(HostThread? listed) {
    final parent = listed?.thread.signals.sideChatOf;
    final sides = sideChats;
    if (listed == null || parent == null || sides == null) return false;
    final key = (environment: listed.environment, thread: parent);
    if (open.value != key || thread.openFailed.value) {
      final above = _listedAt(key);
      if (above == null) return false;
      unawaited(openListed(above));
    }
    sides.openSideChat(key, listed.thread.id);
    return true;
  }

  Future<void> closeSideChat(ThreadKey key) async {
    final listed = _listedAt(key);
    if (listed?.thread.signals.sideChatOf == null ||
        startingSideChats.value.contains(key.thread) ||
        composerDrafts.holds(draftOfThread(key))) {
      return;
    }
    await _deleteUnused(listed!.host, listed.root, key);
  }

  Future<void> _deleteUnused(
    HostBackend host,
    String root,
    ThreadKey key,
  ) async {
    try {
      if (!await host.deleteUnused(root, key.thread)) return;
    } on Object catch (_) {
      return;
    }
    _moveKept(key, null);
    composerDrafts.drop(draftOfThread(key));
    await loadThreads();
  }
}

extension SideChatActions on ThreadSession {
  ThreadKey? get _panelThread {
    final main = _state.main;
    if (main == null) return key;
    final shown = main.open.value;
    return main.sideChats?.holdsSideChat(shown, key.thread) ?? false
        ? shown
        : null;
  }

  bool _isParent(String id) =>
      lineage.value?.rows.any(
        (row) =>
            row.threadId == id &&
            (row.relation == BridgeLineageRelation.parentAgent ||
                row.relation == BridgeLineageRelation.parentThread),
      ) ??
      false;

  SideThreadPlace _placeOf(String id, SideThreadIntent? intent) {
    final child = _state.listedThread(id, host)?.thread.signals.child ?? false;
    if (_isParent(id) || intent == null && !child) return SideThreadPlace.main;
    final settings = _state.chatSettings?.value ?? const ChatSettings();
    return settings.sideThreadPlace(intent ?? SideThreadIntent.primary);
  }

  String? get sideChatRefusal {
    if (draft) return 'Side chats start after the first message.';
    if (_session == null) return 'This thread is not connected.';
    final signals = _state._listedAt(key)?.thread.signals;
    if (signals == null || !signals.child) return null;
    return signals.sideChatOf == null
        ? 'Subagent threads cannot start side chats.'
        : 'Side chats cannot start side chats.';
  }

  Future<bool> startSideChat({String draft = '', SideMessage? message}) async {
    final main = _state.main ?? _state;
    final session = _session;
    final sides = main.sideChats;
    final refusal = sideChatRefusal;
    if (refusal != null || session == null || sides == null) {
      _state.notify(
        NoticeLevel.warning,
        ['Side chat not started.', ?refusal].join(' '),
      );
      return false;
    }
    if (startingSideChat.value) return false;
    startingSideChat.value = true;
    final side = (environment: key.environment, thread: _newThreadId());
    main.startingSideChats.value = {
      ...main.startingSideChats.value,
      side.thread,
    };
    if (draft.isNotEmpty) {
      main.composerDrafts.merge(draftOfThread(side), draft);
    }
    if (_state.main != null) {
      main.showThread?.call();
      if (main.open.value != key) {
        unawaited(
          main.openThread(
            key.thread,
            address: address,
            root: root!,
            host: host,
          ),
        );
      }
    }
    sides.openSideChat(key, side.thread);
    var forked = false;
    try {
      await session.sideChat(side.thread);
      forked = true;
      if (message != null) await _askAside(session, side.thread, message);
      await main.loadThreads();
    } on Object catch (error) {
      sides.dropSideChat(key, side.thread);
      main.composerDrafts.drop(draftOfThread(side));
      _state.notify(
        NoticeLevel.error,
        forked
            ? 'Could not send the side chat message: $error'
            : 'Could not start a side chat: $error',
      );
      if (forked) unawaited(main._deleteUnused(host!, root!, side));
      return false;
    } finally {
      startingSideChat.value = false;
      main.startingSideChats.value = {
        for (final starting in main.startingSideChats.value)
          if (starting != side.thread) starting,
      };
    }
    if (!sides.holdsSideChat(key, side.thread) &&
        !main.composerDrafts.holds(draftOfThread(side))) {
      unawaited(main._deleteUnused(host!, root!, side));
    }
    return true;
  }

  Future<void> _askAside(
    SessionBackend from,
    String side,
    SideMessage message,
  ) async {
    if (_modelChange case final change?) await change;
    final held = await from.permissions();
    final allowed = held == null ? null : _permissionsOver(held);
    final host = this.host!;
    final shots = <BridgeAttachment>[];
    final opened = await host.open(root!, side);
    try {
      if (allowed != null && await opened.permissions() != allowed) {
        await opened.setPermissions(allowed);
      }
      await opened.send(
        message.text,
        steer: false,
        attachments: await _state._withShots(
          message.attachments,
          message.previewAnnotations,
          host,
          shots,
        ),
        reviewComments: message.reviewComments,
        previewAnnotations: message.previewAnnotations,
        threads: message.threads,
      );
    } on Object {
      unawaited(_state._discardShots(host, shots));
      rethrow;
    } finally {
      opened.close();
    }
  }

  BridgePermissions _permissionsOver(BridgePermissions held) {
    final shown = permissions.value;
    return shown.index > held.index &&
            _state._permissionPicks[key]?[_state] != shown
        ? held
        : shown;
  }
}
