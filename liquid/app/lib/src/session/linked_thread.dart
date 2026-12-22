part of 'session_state.dart';

class LinkedThread {
  LinkedThread(
    SessionState main, {
    required this.environment,
    required this.thread,
    required this.label,
  }) : state = SessionState.beside(main) {
    state._readOnly(this);
  }

  final SessionState state;
  final String environment;
  final String thread;
  String label;

  SessionBackend? _source;
  StreamSubscription<BridgeLinkedThreadFrame>? _frames;
  String? _oldest;
  var _closed = false;

  final read = ValueNotifier(false);
  final earlier = ValueNotifier(BridgeEarlierTurns.none);
  final failure = ValueNotifier<BridgeLinkedThreadFailure?>(null);

  void follow(SessionBackend? source) {
    if (_closed || _frames != null && identical(source, _source)) return;
    leave();
    if (source == null) return;
    _source = source;
    _frames = source
        .linkedThread(environment, thread, through: _oldest)
        .listen(_take, onError: _lost);
  }

  void leave() {
    unawaited(_frames?.cancel());
    _frames = null;
    _source = null;
  }

  void retry() {
    final source = _source;
    leave();
    failure.value = null;
    follow(source);
  }

  void _take(BridgeLinkedThreadFrame frame) {
    final shown = state.thread;
    if (frame.view case final view?) {
      _oldest = view.oldest ?? _oldest;
      shown.sessionTitle.value = view.title;
      shown._restore(view.snapshot);
      earlier.value = view.earlier;
      failure.value = null;
      read.value = true;
    } else if (frame.title case final title?) {
      shown.sessionTitle.value = title;
    } else if (frame.turns case final turns?) {
      shown
        .._setTurns(turns)
        .._status();
    } else if (frame.event case final event?) {
      shown._apply(event);
    } else if (frame.earlier case final next?) {
      earlier.value = next;
    } else {
      failure.value = frame.failure;
    }
  }

  void _lost(Object error) {
    if (_source?.outcomeUnknown(error) ?? true) return;
    failure.value = BridgeLinkedThreadFailure(
      problem: BridgeLinkedThreadProblem.unknown,
      message: '$error',
    );
  }

  Future<void> loadEarlier() async {
    final source = _source;
    if (source == null || earlier.value == BridgeEarlierTurns.loading) return;
    earlier.value = BridgeEarlierTurns.loading;
    try {
      await source.linkedThreadEarlier(environment, thread);
    } on Object catch (_) {
      earlier.value = BridgeEarlierTurns.failed;
    }
  }

  Stream<BridgeCommandOutput> output(int item) {
    final ended = state.thread._byId[item]?.outcome;
    late final StreamController<BridgeCommandOutput> shown;
    Future<void> read() async {
      try {
        final source = _source;
        if (source == null) throw StateError('This thread is not connected.');
        final output = await source.linkedCommandOutput(
          environment,
          thread,
          item,
        );
        if (!shown.isClosed) shown.add(output);
      } on Object catch (error) {
        if (!shown.isClosed) shown.addError(error);
      }
    }

    void again() => unawaited(read());
    shown = StreamController(
      onListen: () {
        ended?.addListener(again);
        again();
      },
      onCancel: () {
        ended?.removeListener(again);
        unawaited(shown.close());
      },
    );
    return shown.stream;
  }

  void close() {
    if (_closed) return;
    _closed = true;
    leave();
    unawaited(state.dispose());
  }
}

extension on SessionState {
  void _readOnly(LinkedThread linked) {
    _drafts.remove(_current);
    _current = ThreadSession._(
      this,
      (environment: linked.environment, thread: linked.thread),
      null,
      null,
    )..linked = linked;
    open.value = thread.key;
    current.value = thread;
  }
}
