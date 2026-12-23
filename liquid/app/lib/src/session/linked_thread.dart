part of 'session_state.dart';

class LinkedThread(
  SessionState main, {
  required final String environment,
  required final String thread,
  required var String label,
}) {
  this : state = .beside(main) {
    state._readOnly(this);
  }

  final SessionState state;
  SessionBackend? _source;
  StreamSubscription<BridgeLinkedThreadFrame>? _frames;
  String? _oldest;
  var _closed = false;

  final read = ValueNotifier(false);
  final failure = ValueNotifier<BridgeLinkedThreadFailure?>(null);

  ValueNotifier<BridgeEarlierTurns> get earlier => state.thread.earlier;

  void follow(SessionBackend? source) {
    if (_closed || _frames != null && identical(source, _source)) return;
    leave();
    if (source == null) return;
    _source = source;
    final view = SessionBackend.newView();
    final shown = Confirmations(
      (applied) => source.linkedThreadApplied(view, applied),
    );
    _frames = source
        .linkedThread(view, environment, thread, through: _oldest)
        .listen((frame) {
          try {
            _take(frame);
          } finally {
            unawaited(shown.add());
          }
        }, onError: _lost);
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
      shown._settleEarlier(view.earlier);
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
      shown._settleEarlier(next);
    } else {
      failure.value = frame.failure;
    }
  }

  void _lost(Object error) {
    if (_source?.outcomeUnknown(error) ?? true) return;
    failure.value = BridgeLinkedThreadFailure(
      problem: .unknown,
      message: '$error',
    );
  }

  Future<void> readEarlier() async {
    final source = _source;
    if (source == null || earlier.value == BridgeEarlierTurns.loading) return;
    earlier.value = BridgeEarlierTurns.loading;
    try {
      await source.linkedThreadEarlier(environment, thread);
    } on Object catch (_) {
      state.thread._settleEarlier(.failed);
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
    _current = ._(
      this,
      (environment: linked.environment, thread: linked.thread),
      null,
      null,
    )..linked = linked;
    open.value = thread.key;
    current.value = thread;
  }
}
