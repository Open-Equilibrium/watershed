import 'dart:async';

enum NotificationKind { input, completion }

class ThreadObservation {
  const ThreadObservation({
    this.attention,
    this.request,
    this.failure,
    this.finishedMs,
    this.backgroundWake = false,
  });

  final String? attention;
  final String? request;
  final String? failure;
  final int? finishedMs;
  final bool backgroundWake;
}

const backgroundWakePause = Duration(seconds: 5);

class NotificationGate {
  NotificationGate(this._notify);

  final void Function(String thread, NotificationKind kind) _notify;

  final _last = <String, ThreadObservation>{};
  final _handled = <String, int>{};
  final _failed = <String, String>{};
  final _waiting = <String, ({int at, Timer? timer})>{};
  final _attended = <String, Set<String>>{};

  void observe(
    String thread,
    ThreadObservation next, {
    bool archived = false,
    bool silenced = false,
  }) {
    final prior = _last[thread];
    _last[thread] = next;
    final quiet = archived || silenced;
    final waiting = _waiting[thread];
    if (waiting != null && waiting.at == next.finishedMs && !quiet) {
      if (waiting.timer == null) _wait(thread, waiting.at);
      return;
    }
    _cancel(thread);
    if (prior == null || quiet) _skip(thread, next.finishedMs);
    if (next.failure case final failure? when prior == null) {
      _failed[thread] = failure;
    }
    final fresh = _attend(thread, prior, next);
    if (prior == null || archived) return;
    if (fresh) return _notify(thread, NotificationKind.input);
    final at = next.finishedMs;
    if (at == null || at <= (_handled[thread] ?? -1)) return;
    if (next.backgroundWake) return _wait(thread, at);
    _handled[thread] = at;
    _notify(thread, NotificationKind.completion);
  }

  bool _attend(
    String thread,
    ThreadObservation? prior,
    ThreadObservation next,
  ) {
    final attention = next.attention;
    if (attention == null) {
      _attended.remove(thread);
      return false;
    }
    if (attention == next.failure) {
      final told = _failed[thread] == attention;
      _failed[thread] = attention;
      return !told;
    }
    if (next.request == null) return attention != prior?.attention;
    return (_attended[thread] ??= {}).add(attention);
  }

  void _wait(String thread, int at) => _waiting[thread] = (
    at: at,
    timer: Timer(backgroundWakePause, () {
      _waiting.remove(thread);
      _handled[thread] = at;
      _notify(thread, NotificationKind.completion);
    }),
  );

  void _skip(String thread, int? at) {
    if (at != null && at > (_handled[thread] ?? -1)) _handled[thread] = at;
  }

  void _cancel(String thread) => _waiting.remove(thread)?.timer?.cancel();

  void pause() {
    for (final MapEntry(key: thread, value: waiting)
        in _waiting.entries.toList()) {
      waiting.timer?.cancel();
      _waiting[thread] = (at: waiting.at, timer: null);
    }
  }

  void retain(Set<String> threads) {
    for (final gone in _last.keys.toSet().difference(threads)) {
      _cancel(gone);
      _last.remove(gone);
      _handled.remove(gone);
      _failed.remove(gone);
      _attended.remove(gone);
    }
  }

  void dispose() => retain(const {});
}
