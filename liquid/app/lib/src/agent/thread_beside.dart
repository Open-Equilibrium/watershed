import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/conversation.dart';
import '../session/session_state.dart';
import 'citation_text.dart';

const hostGrace = Duration(seconds: 5);

enum ConversationPlace {
  loading,
  shown,
  failed,
  archived,
  deleted,
  offline,
  unlinked,
}

abstract class ThreadBeside extends ChangeNotifier {
  ThreadBeside(this.main, this._list, this._done) {
    main.recent.addListener(sync);
    main.hostProblems.addListener(sync);
    _moves = main.threadMoves.listen((move) {
      if (move.to == null && isAt(move.from)) unawaited(_recheck());
    });
  }

  final SessionState main;
  final Future<bool> Function() _list;
  final VoidCallback _done;
  late final StreamSubscription<ThreadMove> _moves;

  final _viewers = <Object, bool>{};
  SessionState? _session;
  ThreadSession? _bound;
  var _place = ConversationPlace.loading;
  Timer? _grace;
  var _waited = false;
  var _checking = false;
  var _checked = false;
  var _closed = false;

  BridgeConversationThread? get conversation;

  @protected
  bool get loading => false;

  ConversationPlace get place => _place;

  SessionState? get session => _session;

  @protected
  ThreadSession? get bound => _bound;

  @protected
  bool get closed => _closed;

  String get title => switch (_bound) {
    ThreadSession(draft: false, sessionTitle: ValueListenable(:final value?)) =>
      value,
    _ => conversation?.title ?? '',
  };

  HostThread? get listed => switch (conversation) {
    final at? => main.listedThread(
      at.thread,
      main.hostIn(at.environment)?.host,
    ),
    null => null,
  };

  String? get hostProblem {
    final at = conversation;
    if (at == null) return null;
    for (final MapEntry(key: address, value: problem)
        in main.hostProblems.value.entries) {
      if (main.lastAnsweredAt(address, at.environment) ||
          address != null && address == at.address) {
        return problem;
      }
    }
    return null;
  }

  void show(Object viewer, {required bool visible}) {
    _viewers[viewer] = visible;
    sync();
  }

  void leave(Object viewer) {
    _viewers.remove(viewer);
    scheduleMicrotask(sync);
  }

  bool isAt(ThreadKey key) =>
      key.thread == conversation?.thread &&
      key.environment == conversation?.environment;

  bool get visible => _viewers.containsValue(true);

  bool get unsent => switch (_session) {
    final session? =>
      session.thread.starting.value ||
          session.thread.sending.value > 0 ||
          session.thread.startingSideChat.value ||
          session.thread.draft && !session.composerDrafts.idle,
    null => false,
  };

  @protected
  void sync() {
    if (_closed) return;
    if (!visible) {
      if (unsent) return;
      drop();
      _place = ConversationPlace.loading;
      if (_viewers.isEmpty) _done();
      return;
    }
    _place = loading ? ConversationPlace.loading : _find();
    notifyListeners();
  }

  ConversationPlace _find() {
    final at = conversation;
    if (at == null) {
      startDraft();
      return ConversationPlace.shown;
    }
    final host = main.hostIn(at.environment)?.host;
    final follows = _bound != null && !_bound!.draft && isAt(_bound!.key);
    if (host == null) {
      _checked = false;
      return follows && hostProblem != null ? _shown : _withoutHost();
    }
    _grace?.cancel();
    _grace = null;
    final listed = main.listedThread(at.thread, host);
    if (listed == null) {
      if (!_checked) {
        unawaited(_recheck());
        return follows ? _shown : ConversationPlace.loading;
      }
      drop();
      return ConversationPlace.deleted;
    }
    _checked = false;
    if (listed.thread.archived) {
      drop();
      return ConversationPlace.archived;
    }
    if (!follows) {
      final session = open();
      unawaited(session.place(listed));
    }
    return _shown;
  }

  ConversationPlace get _shown {
    final thread = _bound!;
    return thread.session != null
        ? ConversationPlace.shown
        : thread.openFailed.value
        ? ConversationPlace.failed
        : ConversationPlace.loading;
  }

  ConversationPlace _withoutHost() {
    drop();
    if (hostProblem != null) return ConversationPlace.offline;
    if (_waited) return ConversationPlace.unlinked;
    _grace ??= Timer(hostGrace, () {
      _waited = true;
      sync();
    });
    return ConversationPlace.loading;
  }

  Future<void> _recheck() async {
    if (_checking) return;
    _checking = true;
    _checked = await _list();
    _checking = false;
    sync();
  }

  @protected
  SessionState open() {
    if (_session case final session?) return session;
    final session = _session = SessionState.beside(main);
    session.composerDrafts.createWith(
      (value) => CitationText.fromValue(
        value,
        onOpen: (cite) => unawaited(
          session.openSource(cite.threadId, environment: cite.environmentId),
        ),
      ),
    );
    session.composerDrafts.addListener(notifyListeners);
    _bind();
    session.current.addListener(_rebound);
    return session;
  }

  void retry() {
    drop();
    sync();
  }

  Future<bool> openInMain() async {
    final listed = this.listed;
    if (listed == null) return false;
    main.showThread?.call();
    if (!main.isOpenThread(listed)) {
      await main.openListed(listed, inMain: true);
    }
    return main.isOpenThread(listed);
  }

  @protected
  void startDraft() {}

  @protected
  void startedOrNot() => sync();

  @protected
  void titled() => sync();

  void _bind() {
    _unbind();
    final thread = _bound = _session?.thread;
    thread?.sessionTitle.addListener(titled);
    thread?.openFailed.addListener(sync);
    thread?.starting.addListener(startedOrNot);
    thread?.sending.addListener(_sent);
    thread?.startingSideChat.addListener(_sent);
  }

  void _rebound() {
    _bind();
    sync();
  }

  void _unbind() {
    final thread = _bound;
    _bound = null;
    thread?.sessionTitle.removeListener(titled);
    thread?.openFailed.removeListener(sync);
    thread?.starting.removeListener(startedOrNot);
    thread?.sending.removeListener(_sent);
    thread?.startingSideChat.removeListener(_sent);
  }

  void _sent() {
    if (!visible && !unsent) Timer.run(sync);
  }

  @protected
  void drop() {
    final session = _session;
    if (session == null) return;
    _unbind();
    _session = null;
    session.composerDrafts.removeListener(notifyListeners);
    session.current.removeListener(_rebound);
    unawaited(session.dispose());
  }

  void close() {
    if (_closed) return;
    _closed = true;
    _grace?.cancel();
    main.recent.removeListener(sync);
    main.hostProblems.removeListener(sync);
    unawaited(_moves.cancel());
    drop();
    dispose();
  }
}
