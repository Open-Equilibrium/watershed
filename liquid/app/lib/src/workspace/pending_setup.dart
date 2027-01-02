import 'package:flutter/widgets.dart';

import '../text.dart';
import 'same_content.dart';
import 'workspace_state.dart';

List<E> changed<E>(List<E> now, int of, int at, E Function(E? now)? change) =>
    now.length != of
    ? now
    : [
        ...now.take(at),
        ?change?.call(now.elementAtOrNull(at)),
        ...now.skip(at + 1),
      ];

List<E>? exchanged<E>(List<E> now, E? from, E? to) {
  final at = from == null
      ? now.length
      : now.indexWhere((held) => sameContent(held, from));
  return at < 0 ? null : [...now.take(at), ?to, ...now.skip(at + 1)];
}

class SetupText(String stored) extends TextEditingController {
  this : _base = stored, _latest = stored, super(text: stored);

  String _base;
  String _latest;

  void follow(String stored, {bool editing = true}) {
    _latest = stored;
    if (editing && text != _base && text != stored) return;
    _base = stored;
    writeText(this, TextEditingValue(text: stored));
  }

  bool take(WorkspaceState state) {
    if (_latest != _base) {
      final conflict = text != _base && text != _latest;
      follow(_latest, editing: false);
      if (conflict) {
        state.report(
          'Liquid did not save your edit. This value changed elsewhere.',
        );
      }
      return false;
    }
    if (text == _base) return false;
    _base = _latest = text;
    return true;
  }
}

class SetupQueue(var Object? seen) {
  Object? shown;
  int waiting = 0;
  int refusals = 0;
}

class PendingSetup<T>(
  final WorkspaceState _state,
  final String _id,
  final T _accepted,
  final Object? _seen, [
  final Future<T> Function()? _read,
]) {
  T get value {
    final queue = _state.setups[_id];
    if (queue == null) return _accepted;
    if (!identical(queue.seen, _seen)) {
      queue.seen = _seen;
      if (queue.waiting == 0) {
        _state.setups.remove(_id);
        return _accepted;
      }
    }
    return queue.shown as T;
  }

  Future<void> edit(
    T Function(T now) change,
    Future<void> Function() Function(T next) write,
  ) {
    final base = value;
    final next = change(base);
    if (sameContent(next, base)) return Future.value();
    final queue = _state.setups.putIfAbsent(_id, () => SetupQueue(_seen));
    final refusals = queue.refusals;
    final saving = write(next);
    Future<void> save() async {
      if (refusals != queue.refusals) throw 'dropped';
      var stored = base;
      try {
        if (_read case final read?) stored = await read();
        if (!sameContent(stored, base)) throw 'it changed in the meantime';
        await saving();
      } on Object catch (error) {
        queue.shown = stored;
        queue.refusals++;
        const more = '. Changes made after it were dropped too';
        _state.report(
          'Liquid did not save this change: $error${queue.waiting > 1 ? more : ''}',
        );
        rethrow;
      }
    }

    queue.shown = next;
    queue.waiting++;
    return _state.turn(save).whenComplete(() => queue.waiting--);
  }
}
