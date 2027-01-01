import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'cell_values.dart';
import 'same_content.dart';
import 'media_block.dart' show PendingUpload;
import 'table_data.dart' show cellOf;

typedef RowPlace = ({String table, String row});

class PendingValue(
  final BridgeCell? cell,
  var Future<BridgeApplied?> Function(BridgeCell? from)? _write,
  var BridgeCell? from,
  final String? typed,
) {
  int? _revision;
  Object? _refused;
  BridgeCell? _conflict;
  PendingValue? _before;
  PendingValue? _unsaved;

  PendingValue? get _stored => _revision == null ? _before : this;
}

class PendingValues(
  final bool Function() _keeps,
  final Future<BridgeCell?> Function(RowPlace, String) _read,
  final Future<void> Function(Future<void> Function() work) _turn,
) extends ChangeNotifier {
  final _rows = <RowPlace, Map<String, PendingValue>>{};
  final _uploads = <(RowPlace, String), List<PendingUpload>>{};
  final _copying = <String, Future<void>>{};
  final _readAt = Expando<int>();
  final touched = <RowPlace>{};
  final teller = ValueNotifier<Object?>(null);

  Object? on(String table, String row) => _rows[(table: table, row: row)];

  PendingValue? unread(String table, BridgeRow row, String field) {
    final value = _rows[(table: table, row: row.id)]?[field];
    final saved = value?._revision;
    return saved != null && saved <= (_readAt[row] ?? saved) ? null : value;
  }

  BridgeCell? shown(String table, BridgeRow row, String field) =>
      switch (unread(table, row, field)) {
        final value? => value.cell,
        null => cellOf(row, field),
      };

  Object? refusal(String table, String row, String field) =>
      _rows[(table: table, row: row)]?[field]?._refused;

  Object? get refused => _rows.values
      .expand((fields) => fields.values)
      .map((value) => value._refused)
      .nonNulls
      .firstOrNull;

  Future<void> add(
    RowPlace at,
    String field,
    BridgeCell? cell,
    Future<BridgeApplied?> Function(BridgeCell? from) write, {
    required bool whole,
    BridgeCell? from,
    String? typed,
  }) {
    final before = _rows[at]?[field];
    final value = PendingValue(cell, write, from, typed)
      .._before = before?._stored;
    if (before != null && before._revision == null) {
      if (!whole ||
          from != null &&
              before.from != null &&
              sameContent(from, before.cell ?? emptyValue)) {
        value._unsaved = before;
      }
    }
    return _send(at, field, value);
  }

  Future<void> _send(RowPlace at, String field, PendingValue value) {
    final again = value._refused != null;
    value._refused = null;
    _put(at, field, value);
    return _turn(() async {
      try {
        await _save(value);
        final last = _rows[at]?[field];
        last == value
            ? _put(at, field, value._stored)
            : last?._before = value._stored;
      } on Object catch (error) {
        var refusal = error;
        if (value.from != null && _rows[at]?[field] == value) {
          final current = await _read(at, field).onError((_, _) => null);
          if (current != null && !sameContent(current, value.from)) {
            value._conflict = current;
            final shown = switch (current.kind) {
              .number => current.number,
              .empty => 'empty',
              _ => current.text ?? current.kind.name,
            };
            refusal = '$error: $shown';
          }
        }
        final last = _rows[at]?[field] == value;
        final keeps =
            value.from != null || again || value._unsaved != null || _keeps();
        if (keeps) value._refused = refusal;
        if (last) _put(at, field, keeps ? value : value._stored);
        if (!again && value.from == null && !(last && keeps)) rethrow;
      }
    });
  }

  Future<void> _save(PendingValue value) async {
    if (value._unsaved case final earlier? when earlier._refused != null) {
      if (value.from == null) {
        await _save(earlier);
        value._before = earlier._stored;
      } else {
        value.from = earlier.from;
      }
    }
    value._unsaved = null;
    final revision = (await value._write!(value.from))?.revision ?? 0;
    value
      .._write = null
      .._refused = null;
    if (revision == 0) return;
    value
      .._revision = revision
      .._before = null;
  }

  Future<void> tryAgain(RowPlace place, String cell) => Future.wait([
    for (final MapEntry(key: at, value: fields) in {..._rows}.entries)
      for (final MapEntry(key: field, :value) in fields.entries)
        if (value._refused != null &&
            (value._conflict == null || (place, cell) == (at, field)))
          _retry(at, field, value),
  ]);

  Future<void> _retry(RowPlace at, String field, PendingValue value) {
    if (value._conflict case final current?) {
      value.from = current;
      value._conflict = null;
    }
    return _send(at, field, value);
  }

  void discard([RowPlace? only, String? cell]) {
    for (final MapEntry(key: at, value: fields) in {..._rows}.entries) {
      for (final MapEntry(key: field, :value) in fields.entries) {
        if (value._refused == null) continue;
        if (only == null || (only, cell) == (at, field)) {
          _put(at, field, value._stored);
        }
      }
    }
  }

  List<PendingUpload> uploads(String table, String row, String field) =>
      _uploads[((table: table, row: row), field)] ?? const [];

  Future<T> uploading<T>(
    RowPlace at,
    String field,
    List<PendingUpload> files,
    Future<T> Function() copy,
  ) async {
    _uploads[(at, field)] = files;
    _put(at, field, _rows[at]?[field]);
    try {
      return await copy();
    } finally {
      _uploads.remove((at, field));
      _put(at, field, _rows[at]?[field]);
    }
  }

  Future<void> copyInTurn(String table, Future<void> Function() copy) =>
      _copying[table] = (_copying[table] ?? Future.value())
          .then((_) => copy())
          .onError((_, _) {});

  void read(BridgeAnswer answer) {
    for (final row in [
      ...answer.rows,
      for (final group in answer.groups) ...group.rows,
      for (final sub in answer.subs)
        for (final cell in sub.cells) ...cell.rows,
    ]) {
      _readAt[row] = answer.revision;
    }
  }

  void _put(RowPlace at, String field, PendingValue? value) {
    _rows[at] = {
      for (final MapEntry(:key, value: held) in {...?_rows[at]}.entries)
        if (key != field) key: held,
      field: ?value,
    };
    if (touched.isEmpty) {
      scheduleMicrotask(() {
        if (hasListeners) notifyListeners();
        touched.clear();
      });
    }
    touched.add(at);
  }
}
