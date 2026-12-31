import 'dart:async';

import 'package:flutter/widgets.dart';

import 'controls.dart';

mixin Holds<W extends StatefulWidget> on State<W> {
  final _held = <Held>[];

  Held<T> hold<T extends Object>(
    String name,
    Future<T> Function() read, {
    bool quiet = false,
  }) {
    final held = Held<T>._(this, name, read, quiet);
    _held.add(held);
    unawaited(held.read());
    return held;
  }

  Future<void> readHeld() => [for (final held in _held) held.read()].wait;

  void _show(VoidCallback change) => mounted ? setState(change) : change();
}

class Held<T extends Object>._(
  final Holds _state,
  final String _name,
  final Future<T> Function() _read,
  final bool _quiet,
) {
  T? value;
  String? _unread;
  String? _refused;
  var acting = false;
  var _reads = 0;
  var _changes = 0;
  var _pending = 0;

  String? get problem => _refused ?? _unread;

  set problem(String? problem) => _state._show(() => _refused = problem);

  bool get reading => value == null && problem == null;

  Future<void> read() async {
    final (reading, changes) = (++_reads, _changes);
    try {
      final read = await Future.sync(_read);
      if (reading != _reads) return;
      _state._show(() {
        _unread = null;
        if (changes == _changes) value = read;
      });
    } on Object catch (error) {
      if (reading != _reads || _quiet && value != null) return;
      _state._show(() => _unread = 'Could not read the $_name: $error');
    }
  }

  Future<bool> change(
    T next,
    Future<void> Function() send, {
    String? name,
  }) async {
    _changes++;
    _pending++;
    _state._show(() {
      value = next;
      if (_pending == 1) _refused = null;
    });
    try {
      await send();
      return true;
    } on Object catch (error) {
      problem = [
        ?_refused,
        'Could not save the ${name ?? _name}: $error',
      ].join('\n');
      return false;
    } finally {
      if (--_pending == 0 && _refused != null && _state.mounted) {
        unawaited(read());
      }
    }
  }

  Future<bool> act(String failure, Future<void> Function() send) async {
    if (acting) return false;
    _state._show(() {
      acting = true;
      _refused = null;
    });
    Object? refused;
    try {
      await send();
      if (_state.mounted) await read();
    } on Object catch (error) {
      refused = error;
    }
    _state._show(() {
      acting = false;
      if (refused != null) _refused = '$failure: $refused';
    });
    return refused == null;
  }

  Future<bool> refresh() => act('', () async {});

  List<Widget> rows(List<Widget> Function(T value) build) => [
    if (value case final value?)
      ...build(value)
    else if (reading)
      const LoadingRow(),
    if (problem case final problem?) WarningNotice(problem, danger: true),
  ];
}
