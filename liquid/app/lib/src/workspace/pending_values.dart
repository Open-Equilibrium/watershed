import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart' show FieldKind;
import 'cell_values.dart';
import 'same_content.dart';
import 'media_block.dart' show PendingUpload;
import 'table_data.dart' show TableData, cellOf;

typedef RowPlace = ({String table, String row});

class PendingRow() {
  late Future<String?> id;
  final cells = <String, BridgeCell>{};
}

class NewCard(
  final String place,
  final TableData data,
  final List<BridgeFilter> filters,
) extends PendingRow {
  String? created;
  Future<String?> create([Future<String?>? failed]) {
    if (failed != null && id != failed) return id;
    return id = data
        .addTo(data.block, cells, filters, last: true)
        .then((row) => created = row);
  }

  bool interrupted = false;
  bool used = false;
}

class UnsentText(
  final Object place,
  var String text,
  final Object? from, {
  final PendingRow? target,
  final String? field,
}) {
  String? refusal;
  Object get _attempt => (retry ?? this, text);
  VoidCallback? retry;
}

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

  BridgeCell? get original => _refused == null ? cell : from ?? cell;

  PendingValue? get _stored => _revision == null ? _before : this;
}

class PendingValues(
  final bool Function() _keeps,
  final Future<(BridgeCell, int)?> Function(RowPlace, String) _read,
  final Future<T> Function<T>(Future<T> Function() work) _turn,
  final void Function(Future<void>) _track,
) extends ChangeNotifier {
  final _rows = <RowPlace, Map<String, PendingValue>>{};
  final _uploads = <(RowPlace, String), List<PendingUpload>>{};
  final _copying = <String, Future<void>>{};
  final _readAt = Expando<int>();
  final touched = <RowPlace>{};
  final teller = ValueNotifier<Object?>(null);

  Object? on(String table, String row) => _rows[(table: table, row: row)];

  PendingValue? value(String table, String? row, String field) =>
      row == null ? null : _rows[(table: table, row: row)]?[field];

  PendingValue? unread(String table, BridgeRow row, String field) {
    final value = this.value(table, row.id, field);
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

  Iterable<(RowPlace, String, CellRefusal)> get refused sync* {
    for (final MapEntry(key: at, :value) in _rows.entries) {
      for (final MapEntry(key: field, value: edit) in value.entries) {
        if (edit._refused case final why?) yield (at, field, why);
      }
    }
  }

  final drafts = <UnsentText>{};

  UnsentText? draft(NewCard? row, String field) =>
      row == null || row.created != null
      ? null
      : drafts.where((d) => d.target == row && d.field == field).firstOrNull;

  void title(NewCard row, BridgeField field, String text) {
    final id = field.id;
    if (draft(row, id) case final held?) {
      held.text = text;
      if (held.refusal != null) notifyListeners();
      return;
    }
    final data = row.data;
    final from = row.cells[id] ?? emptyValue;
    final entry = UnsentText(data.block, text, from, target: row, field: id);
    send(entry, row.id, row.create, (id) async {
      if (entry.text != (from.text ?? '')) {
        await data.saveTyped(id!, field, entry.text, from, inTurn: true);
      }
    });
  }

  Future<R> after<T, R>(Future<T> creating, Future<R> Function(T) write) =>
      _turn(() => creating.then(write));

  void send<T>(
    UnsentText draft,
    Future<T> creating,
    Future<T> Function(Future<T>) retry,
    Future<void> Function(T) write,
  ) {
    drafts.add(draft);
    Future<void> save() async {
      var created = false;
      try {
        await after(creating, (target) {
          created = true;
          return write(target);
        });
        drafts.remove(draft);
      } on Object catch (error) {
        draft.refusal = '$error';
        draft.retry = () {
          if (draft.refusal == null || !drafts.contains(draft)) return;
          if (!created) creating = retry(creating);
          draft.refusal = null;
          notifyListeners();
          _track(save());
        };
        if (hasListeners) notifyListeners();
      }
    }

    _track(save());
  }

  void keep(UnsentText draft) {
    drafts.add(draft);
    scheduleMicrotask(() {
      if (hasListeners) notifyListeners();
    });
  }

  void discardDraft(UnsentText draft) {
    drafts.remove(draft);
    notifyListeners();
  }

  Map<Object, String> get refusals => {
    for (final draft in drafts) draft._attempt: ?draft.refusal,
    for (final (_, _, why) in refused) why: why.message,
  };

  final _queued = <PendingValue, (RowPlace, String)>{};

  Future<BridgeCell?> afterRange(String table, BridgeRow row, String field) =>
      _after((table: table, row: row.id), field, _readAt[row]);

  Future<BridgeCell?> _after(RowPlace at, String field, int? before) async {
    if (before == null) return null;
    if (await _read(at, field) case (final cell, final revision)
        when revision == before + 1) {
      return cell;
    }
    return null;
  }

  Future<T> localChange<T>(
    Future<T> Function() change, {
    bool Function(T)? applied,
  }) async {
    final queued = <(RowPlace, String), PendingValue>{};
    _queued.forEach((value, at) => queued.putIfAbsent(at, () => value));
    final following = <(RowPlace, String, PendingValue, int)>[];
    for (final MapEntry(key: (at, field), value: first) in queued.entries) {
      if (await _read(at, field) case (final cell, final revision)
          when sameContent(cell, first.from)) {
        following.add((at, field, first, revision));
      }
    }
    final done = await change();
    if (applied?.call(done) ?? done != null) {
      for (final (at, field, first, before) in following) {
        first.from = await _after(at, field, before) ?? first.from;
      }
    }
    return done;
  }

  Future<void> add(
    RowPlace at,
    String field,
    BridgeCell? cell,
    Future<BridgeApplied?> Function(BridgeCell? from) write, {
    required bool whole,
    required bool inTurn,
    bool reportInvalid = false,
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
    return _send(
      at,
      field,
      value,
      inTurn: inTurn,
      reportInvalid: reportInvalid,
    );
  }

  Future<void> _send(
    RowPlace at,
    String field,
    PendingValue value, {
    bool inTurn = false,
    bool reportInvalid = false,
  }) {
    final again = value._refused != null;
    value._refused = null;
    _put(at, field, value);
    Future<void> save() async {
      _queued.remove(value);
      try {
        await _save(value);
        final last = _rows[at]?[field];
        last == value
            ? _put(at, field, value._stored)
            : last?._before = value._stored;
      } on Object catch (error) {
        BridgeCell? conflict;
        if (value.from != null && _rows[at]?[field] == value) {
          final current = (await _read(at, field))?.$1;
          if (!sameContent(current, value.from)) conflict = current;
        }
        final last = _rows[at]?[field] == value;
        final guarded =
            value.from != null && (!reportInvalid || conflict != null);
        final keeps = guarded || again || value._unsaved != null || _keeps();
        if (keeps) value._refused = CellRefusal(error, value, conflict);
        if (last) _put(at, field, keeps ? value : value._stored);
        if (!again && !guarded && !(last && keeps)) rethrow;
      }
    }

    if (inTurn) return save();
    if (value.from != null) _queued[value] = (at, field);
    return _turn(save);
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
    for (final (at, field, why) in refused.toList())
      if (!why._edit.whole || why == seen) _retry(at, field, why._edit),
  ]);

  Future<void> _retry(RowPlace at, String field, PendingValue value) {
    value.from = value._refused?.conflict ?? value.from;
    return _send(at, field, value);
  }

  void discard(RowPlace at, String field) {
    final value = _rows[at]?[field];
    if (value?._refused != null) _put(at, field, value!._stored);
  }

  void discardSeen(Map<Object, String> seen) {
    drafts.removeWhere(
      (draft) => draft.refusal != null && seen[draft._attempt] == draft.refusal,
    );
    for (final (at, field, why) in refused.toList()) {
      if (seen.containsKey(why)) discard(at, field);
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
