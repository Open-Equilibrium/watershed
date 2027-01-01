import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart' show FieldKind;
import 'cell_values.dart';
import 'same_content.dart';
import 'media_block.dart' show PendingUpload;
import 'table_data.dart' show cellOf;

typedef RowPlace = ({String table, String row});

class CellRefusal(
  final Object _error,
  final PendingValue _edit,
  final BridgeCell? conflict,
) {
  String? get typed => _edit.typed ?? _edit.cell?.text;

  Object? get _shown => switch (conflict?.kind) {
    .empty => 'empty',
    .text || .date => conflict!.text,
    .number => conflict!.number,
    _ => null,
  };

  String get message => _shown == null ? '$_error' : '$_error: $_shown';

  bool canRetry(BridgeField field) =>
      (_edit.from == null || field.kind == _edit.kind) &&
      (conflict == null || _shown != null && fits(field, conflict));
}

class UnsentText(
  final Object place,
  final String text,
  var Object? from, {
  var Future<String?>? target,
}) {
  String? refusal;
  VoidCallback? retry;
}

class PendingValue(
  final BridgeCell? cell,
  var Future<BridgeApplied?> Function(BridgeCell? from)? _write,
  var BridgeCell? from,
  final String? typed,
  final FieldKind? kind,
  final bool whole,
) {
  int? _revision;
  CellRefusal? _refused;
  PendingValue? _before;
  PendingValue? _unsaved;

  PendingValue? get _stored => _revision == null ? _before : this;
}

class PendingValues(
  final bool Function() _keeps,
  final Future<BridgeCell?> Function(RowPlace, String) _read,
  final Future<void> Function(Future<void> Function() work) _turn,
  final void Function(Future<void>) _track,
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

  CellRefusal? refusal(String table, String row, String field) =>
      _rows[(table: table, row: row)]?[field]?._refused;

  final drafts = <UnsentText>{};

  void send(
    UnsentText draft,
    Future<String> Function() create,
    Future<void> Function(String id) write,
  ) {
    drafts.add(draft);
    Future<void> save() async {
      String? id;
      try {
        id = await (draft.target ??= create());
        await write(id!);
        drafts.remove(draft);
      } on Object catch (error) {
        if (id == null) draft.target = null;
        draft.refusal = '$error';
        if (hasListeners) notifyListeners();
      }
    }

    draft.retry = () {
      if (draft.refusal == null || !drafts.contains(draft)) return;
      draft.refusal = null;
      notifyListeners();
      _track(save());
    };
    _track(save());
  }

  void discardDraft(UnsentText draft) {
    drafts.remove(draft);
    notifyListeners();
  }

  Object? get refused =>
      drafts.map((draft) => draft.refusal).nonNulls.firstOrNull ??
      _rows.values
          .expand((fields) => fields.values)
          .map((value) => value._refused?.message)
          .nonNulls
          .firstOrNull;

  Future<void> add(
    RowPlace at,
    String field,
    BridgeCell? cell,
    Future<BridgeApplied?> Function(BridgeCell? from) write, {
    required bool whole,
    required FieldKind? kind,
    BridgeCell? from,
    String? typed,
  }) {
    final before = _rows[at]?[field];
    final value = PendingValue(cell, write, from, typed, kind, whole)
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
        BridgeCell? conflict;
        if (value.from != null && _rows[at]?[field] == value) {
          final current = await _read(at, field).onError((_, _) => null);
          if (!sameContent(current, value.from)) conflict = current;
        }
        final last = _rows[at]?[field] == value;
        final keeps =
            value.from != null || again || value._unsaved != null || _keeps();
        if (keeps) value._refused = CellRefusal(error, value, conflict);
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

  Future<void> tryAgain(CellRefusal seen) => Future.wait([
    for (final MapEntry(key: at, value: fields) in {..._rows}.entries)
      for (final MapEntry(key: field, :value) in fields.entries)
        if (value._refused != null &&
            (!value.whole || identical(value._refused, seen)))
          _retry(at, field, value),
  ]);

  Future<void> _retry(RowPlace at, String field, PendingValue value) {
    value.from = value._refused?.conflict ?? value.from;
    return _send(at, field, value);
  }

  void discard([RowPlace? only, String? cell]) {
    if (only == null) drafts.removeWhere((draft) => draft.refusal != null);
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
