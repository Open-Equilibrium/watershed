import 'dart:async';

import 'package:flutter/foundation.dart';

import '../diff/diff_settings.dart';
import '../rust/api/conversation.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/workspace_state.dart';
import 'agent_cards.dart';
import 'chat_settings.dart';
import 'citation_text.dart';

const hostGrace = Duration(seconds: 5);
const _titleRunes = 250;

enum ConversationPlace {
  loading,
  shown,
  failed,
  archived,
  deleted,
  offline,
  unlinked,
}

class ConversationBlocks {
  ConversationBlocks({
    required this.main,
    required this.onDiff,
    required this.onHosts,
    required this.onRun,
    required this.onTerminal,
    required this.diffSettings,
    this.cards,
    this.chatSettings,
    this.openCode,
  });

  final SessionState main;
  final AgentCards? cards;
  final ChatSettingsController? chatSettings;
  final ValueChanged<String>? openCode;
  final ValueChanged<int> onDiff;
  final VoidCallback onHosts;
  final ValueChanged<String> onRun;
  final ValueChanged<String> onTerminal;
  final DiffSettingsController diffSettings;

  final _held = <(String, String), ConversationBlockSession>{};
  Future<bool>? _listing;

  Future<bool> _list() =>
      _listing ??= main.loadThreads().whenComplete(() => _listing = null);

  ConversationBlockSession of(
    WorkspaceState workspace,
    String page,
    String block,
  ) => _held[(page, block)] ??= ConversationBlockSession._(
    main,
    workspace,
    page,
    block,
    _list,
    () => _held.remove((page, block))?._close(),
  );

  bool shows(HostThread listed) => _held.values.any(
    (held) =>
        held._visible &&
        held.place == ConversationPlace.shown &&
        held._isAt((environment: listed.environment, thread: listed.thread.id)),
  );

  void dispose() {
    for (final held in [..._held.values]) {
      held._close();
    }
    _held.clear();
  }
}

class ConversationBlockSession extends ChangeNotifier {
  ConversationBlockSession._(
    this.main,
    this.workspace,
    this.page,
    this.block,
    this._list,
    this._done,
  ) {
    main.recent.addListener(_sync);
    main.hostProblems.addListener(_sync);
    _moves = main.threadMoves.listen((move) {
      if (move.to == null && _isAt(move.from)) unawaited(_recheck());
    });
  }

  final SessionState main;
  final WorkspaceState workspace;
  final String page;
  final String block;
  final Future<bool> Function() _list;
  final VoidCallback _done;
  late final StreamSubscription<ThreadMove> _moves;

  final _viewers = <Object, bool>{};
  BridgeConversation? _record;
  SessionState? _session;
  ThreadSession? _bound;
  var _place = ConversationPlace.loading;
  Timer? _grace;
  var _waited = false;
  var _checking = false;
  var _checked = false;
  var _fresh = false;
  var _closed = false;
  var _reads = 0;
  String? _followed;

  BridgeConversation? get record => _record;

  ConversationPlace get place => _place;

  SessionState? get session => _session;

  BridgeConversationThread? get conversation => _fresh ? null : _record?.thread;

  bool get isNew => _record != null && conversation == null;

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
    _sync();
  }

  void leave(Object viewer) {
    _viewers.remove(viewer);
    scheduleMicrotask(_sync);
  }

  Future<void> read() async {
    final read = ++_reads;
    final answer = await workspace.read(
      query(BridgeQueryKind.conversation, page: page, block: block),
    );
    if (_closed || read != _reads) return;
    _record = answer.conversation;
    _sync();
  }

  Future<void> choose(HostThread listed) {
    final environment = main.environmentOf(listed.address);
    if (environment == null) return Future.value();
    final unsent = isNew ? _session?.composerDrafts.composer.text.trim() : null;
    if (unsent != null && unsent.isNotEmpty) {
      main.composerDrafts.merge(
        draftOfThread((environment: environment, thread: listed.thread.id)),
        unsent,
      );
    }
    return _keep(
      BridgeConversationThread(
        address: listed.address,
        environment: environment,
        thread: listed.thread.id,
        title: _clipped(listed.thread.title),
      ),
    );
  }

  void startNew() {
    _fresh = true;
    _sync();
  }

  void retry() {
    _drop();
    _sync();
  }

  Future<bool> openInMain() async {
    final listed = this.listed;
    if (listed == null) return false;
    main.showThread?.call();
    if (!main.isOpenThread(listed)) await main.openListed(listed);
    return main.isOpenThread(listed);
  }

  Future<void> _keep(BridgeConversationThread next) async {
    _fresh = false;
    _reads++;
    final known = _record?.thread == next;
    _record = BridgeConversation(thread: next, height: _record?.height);
    _sync();
    if (known) return;
    try {
      await workspace.apply(
        mutation(
          BridgeMutationKind.setConversation,
          page: page,
          block: block,
          conversation: next,
        ),
      );
    } on Object {
      if (!_closed) await read().onError((_, _) {});
    }
  }

  bool _isAt(ThreadKey key) =>
      key.thread == conversation?.thread &&
      key.environment == conversation?.environment;

  bool get _visible => _viewers.containsValue(true);

  bool get _unsent => switch (_session) {
    final session? =>
      session.thread.starting.value ||
          session.thread.sending.value > 0 ||
          session.thread.draft && !session.composerDrafts.idle,
    null => false,
  };

  void _sync() {
    if (_closed) return;
    if (!_visible) {
      if (_unsent) return;
      _drop();
      _place = ConversationPlace.loading;
      if (_viewers.isEmpty) _done();
      return;
    }
    _place = _record == null ? ConversationPlace.loading : _find();
    notifyListeners();
  }

  ConversationPlace _find() {
    final at = conversation;
    if (at == null) {
      _draft();
      return ConversationPlace.shown;
    }
    final host = main.hostIn(at.environment)?.host;
    final follows = _bound != null && !_bound!.draft && _isAt(_bound!.key);
    if (host == null) {
      _checked = false;
      return follows && hostProblem != null ? _shown : _withoutHost();
    }
    _grace?.cancel();
    _grace = null;
    final listed = main.listedThread(at.thread, host);
    if (listed == null) {
      if (!_checked) {
        if (!_checking) unawaited(_recheck());
        return follows ? _shown : ConversationPlace.loading;
      }
      _drop();
      return ConversationPlace.deleted;
    }
    _checked = false;
    if (listed.thread.archived) {
      _drop();
      return ConversationPlace.archived;
    }
    if (!follows) {
      final session = _open();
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
    _drop();
    if (hostProblem != null) return ConversationPlace.offline;
    if (_waited) return ConversationPlace.unlinked;
    _grace ??= Timer(hostGrace, () {
      _waited = true;
      _sync();
    });
    return ConversationPlace.loading;
  }

  Future<void> _recheck() async {
    _checking = true;
    _checked = await _list();
    _checking = false;
    _sync();
  }

  SessionState _open() {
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

  void _draft() {
    if (_bound case final thread? when thread.draft || thread.starting.value) {
      return;
    }
    _drop();
    unawaited(_open().loadStart());
  }

  void _bind() {
    _unbind();
    final thread = _bound = _session?.thread;
    thread?.sessionTitle.addListener(_titled);
    thread?.openFailed.addListener(_sync);
    thread?.starting.addListener(_startedOrNot);
    thread?.sending.addListener(_sent);
  }

  void _rebound() {
    _bind();
    _sync();
  }

  void _unbind() {
    final thread = _bound;
    _bound = null;
    thread?.sessionTitle.removeListener(_titled);
    thread?.openFailed.removeListener(_sync);
    thread?.starting.removeListener(_startedOrNot);
    thread?.sending.removeListener(_sent);
  }

  void _sent() {
    if (!_visible && !_unsent) Timer.run(_sync);
  }

  void _startedOrNot() {
    final thread = _bound!;
    if (thread.starting.value) return;
    final environment = thread.key.environment;
    if (thread.draft || environment == null) return Timer.run(_sync);
    unawaited(
      _keep(
        BridgeConversationThread(
          address: thread.address,
          environment: environment,
          thread: thread.key.thread,
          title: _clipped(thread.sessionTitle.value ?? ''),
        ),
      ),
    );
  }

  void _titled() {
    _sync();
    final thread = _bound;
    final title = _clipped(thread?.sessionTitle.value ?? '');
    if (thread == null ||
        thread.draft ||
        thread.starting.value ||
        title.isEmpty ||
        title == conversation?.title ||
        title == _followed ||
        !_isAt(thread.key)) {
      return;
    }
    _followed = title;
    unawaited(
      workspace
          .apply(
            mutation(
              BridgeMutationKind.followConversationTitle,
              page: page,
              block: block,
              text: title,
            ),
            shouldReport: (_) => false,
          )
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  void _drop() {
    final session = _session;
    if (session == null) return;
    _unbind();
    _session = null;
    session.composerDrafts.removeListener(notifyListeners);
    session.current.removeListener(_rebound);
    unawaited(session.dispose());
  }

  void _close() {
    if (_closed) return;
    _closed = true;
    _grace?.cancel();
    main.recent.removeListener(_sync);
    main.hostProblems.removeListener(_sync);
    unawaited(_moves.cancel());
    _drop();
    dispose();
  }
}

String _clipped(String title) =>
    String.fromCharCodes(title.runes.take(_titleRunes));
