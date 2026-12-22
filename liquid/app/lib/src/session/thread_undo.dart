import 'package:flutter/foundation.dart';

import 'session_state.dart';

enum Undoable {
  settle('Settled', 'thread'),
  snooze('Snoozed', 'thread'),
  unpin('Unpinned', 'thread'),
  archive('Archived', 'thread'),
  discard('Discarded', 'draft');

  const Undoable(this._done, this._thing);

  final String _done;
  final String _thing;

  String _count(int count) => '$count $_thing${count == 1 ? '' : 's'}';

  String done(int count) => '$_done ${_count(count)}';

  String undone(int count) => 'Undid $name of ${_count(count)}';
}

typedef _Offer = ({
  Undoable action,
  Object thread,
  Future<String?> Function() undo,
  VoidCallback? kept,
});

class ThreadUndo extends ChangeNotifier {
  ThreadUndo(this._state);

  final SessionState _state;
  final _offers = <_Offer>[];
  Notice? _shown;

  bool ownsKey = false;

  bool get offered => _offers.isNotEmpty;

  void offer(
    Undoable action,
    Object thread,
    Future<String?> Function() undo, {
    VoidCallback? kept,
  }) {
    _offers.add((action: action, thread: thread, undo: undo, kept: kept));
    ownsKey = true;
    _show();
  }

  void outdate(Object thread, Set<Undoable> actions) => _drop(
    (offer) => offer.thread == thread && actions.contains(offer.action),
  );

  void expire() => _drop((_) => true);

  void _drop(bool Function(_Offer offer) gone) {
    final dropped = _offers.where(gone).toList();
    if (dropped.isEmpty) return;
    _offers.removeWhere(gone);
    for (final offer in dropped) {
      offer.kept?.call();
    }
    _show();
  }

  List<_Offer> get _latest {
    final action = _offers.lastOrNull?.action;
    return _offers.reversed
        .takeWhile((offer) => offer.action == action)
        .toList();
  }

  void _show() {
    final shown = _shown;
    _shown = null;
    if (shown != null) _state.withdraw(shown);
    final latest = _latest;
    if (latest.isNotEmpty) {
      _shown = _state.notify(
        NoticeLevel.info,
        latest.first.action.done(latest.length),
        undo: undoLatest,
      );
    }
    notifyListeners();
  }

  Future<void> undoLatest() async {
    final latest = _latest;
    if (latest.isEmpty) return;
    final action = latest.first.action;
    _offers.removeWhere(latest.contains);
    _show();
    final outcomes = await Future.wait([
      for (final offer in latest) _undo(offer),
    ]);
    final undone = outcomes.where((outcome) => outcome).length;
    if (undone > 0) _state.notify(NoticeLevel.info, action.undone(undone));
  }

  Future<bool> _undo(_Offer offer) async {
    String? problem;
    try {
      problem = await offer.undo();
      if (problem != null) {
        _offers.insert(0, offer);
        notifyListeners();
      }
    } on Object catch (error) {
      problem = '$error';
    }
    if (problem == null) return true;
    _state.notify(NoticeLevel.error, switch (offer.action) {
      Undoable.snooze => 'Failed to wake thread: $problem',
      Undoable.discard => 'Failed to restore draft: $problem',
      final action => 'Failed to undo ${action.name}: $problem',
    });
    return false;
  }
}
