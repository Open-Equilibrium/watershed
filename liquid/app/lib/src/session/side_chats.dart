part of 'session_state.dart';

const newSideChat = 'Side chat';
const newSubagent = 'Subagent';

abstract interface class SideChats() {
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
    await _deleteUnused(listed!.host, listed.address, listed.root, key);
  }

  Future<void> _deleteUnused(
    HostBackend host,
    String? address,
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
    await loadThreadsOf(address);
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
            row.thread == id &&
            (row.relation == .parentAgent || row.relation == .parentThread),
      ) ??
      false;

  SideThreadPlace _placeOf(String id, SideThreadIntent? intent) {
    final child = _state.listedThread(id, host)?.thread.signals.child ?? false;
    if (_isParent(id) || intent == null && !child) return .main;
    final settings = _state.chatSettings?.value ?? const ChatSettings();
    return settings.sideThreadPlace(intent ?? .primary);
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

  Future<_Delivery> _checkSide(SendAttempt at, String prompt) async {
    if (at.parent == null) return .unknown;
    try {
      final original = _state._in(at.environment);
      final listed = await _listedOn(original, at.thread);
      if (listed == null || listed.thread.signals.sideChatOf != at.parent) {
        return .unknown;
      }
      final opened = await original.open(listed.root, at.thread);
      final first = (await opened.turns().whenComplete(opened.close))
          .firstOrNull;
      final here = at.environment == key.environment && at.parent == key.thread;
      if (first == null && here) return .retry;
      if (first?.prompt != prompt) return .unknown;
      if (here && !_left) {
        (_state.main ?? _state).sideChats?.openSideChat(key, at.thread);
      }
      return .sent;
    } on Object {
      return .unknown;
    }
  }

  Future<bool> startSideChat({
    String draft = '',
    OutgoingMessage? message,
  }) async {
    final main = _state.main ?? _state;
    final session = _session;
    final sides = main.sideChats;
    final refusal = sideChatRefusal;
    if (refusal != null || session == null || sides == null) {
      _state.notify(.warning, ['Side chat not started.', ?refusal].join(' '));
      return false;
    }
    if (startingSideChat.value) return false;
    startingSideChat.value = true;
    final previous = message?.attempt?.thread;
    final side = (
      environment: key.environment,
      thread:
          previous ??
          message?.id?.replaceFirst('msg-', 'thread-') ??
          newThreadId(),
    );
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
      if (!await _canContinue(session)) {
        throw _left || !identical(session, _session)
            ? 'You left the thread before it began.'
            : 'This thread needs Full Access.';
      }
      if (message != null) await beforeDispatch(message, side: side.thread);
      if (message?.unknown != true) {
        final listed = previous == null
            ? main._listedAt(side)?.thread
            : (await _listedOn(host!, previous))?.thread;
        if (listed == null) {
          await session.sideChat(side.thread);
        } else if (listed.signals.sideChatOf != key.thread) {
          throw 'This side chat no longer belongs to the thread.';
        }
      }
      forked = true;
      if (message != null) {
        await _askAside(message, side.thread);
        main.composerDrafts.finished(message, true);
      }
      await main.loadThreadsOf(address);
    } on Object catch (error) {
      sides.dropSideChat(key, side.thread);
      if (!forked && session.outcomeUnknown(error)) message?.unknown = true;
      final keep = message?.unknown ?? false;
      if (!keep) main.composerDrafts.drop(draftOfThread(side));
      _state.notify(
        .error,
        forked
            ? 'Could not send the side chat message: $error'
            : 'Could not start a side chat: $error',
      );
      if (forked && !keep) {
        unawaited(main._deleteUnused(host!, address, root!, side));
      }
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
      unawaited(main._deleteUnused(host!, address, root!, side));
    }
    return true;
  }

  Future<void> _askAside(OutgoingMessage message, String side) async {
    if (_modelChange case final change?) await change;
    final opened = await host!.open(root!, side);
    try {
      if (await opened.permissions() != .fullAccess) {
        throw 'This side chat needs Full Access.';
      }
      await _dispatch(opened, message);
    } finally {
      opened.close();
    }
  }
}
