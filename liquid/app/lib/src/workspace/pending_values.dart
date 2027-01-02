import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart' show FieldKind;
import 'cell_values.dart';
import 'media_block.dart' show PendingUpload;
import 'table_data.dart' show TableData, cellOf;

typedef RowPlace = ({String table, String row});

class PendingRow() {
  late Future<String?> id;
}

class NewCard(
  final String place,
  final TableData data,
  final List<BridgeFilter> filters,
) extends PendingRow {
  final cells = <String, BridgeCell>{};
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

typedef DraftKey = ({String owner, String? row, String? field, String? view});

DraftKey draftAt(String owner, {String? row, String? field, String? view}) =>
    (owner: owner, row: row, field: field, view: view);

typedef DraftTarget = ({DraftKey id, PendingValues pending, int version});

class UnsentText(
  final DraftKey place,
  var String text, {
  final Object? from,
  var PendingRow? target,
  var int? revision,
}) {
  String? refusal;
  Object get _attempt => (retry ?? this, text);
  VoidCallback? retry;
}

class CellRefusal(
  DraftKey place,
  Object error,
  final PendingValue _edit,
  (int, BridgeCell)? current,
) extends UnsentText {
  this
    : super(
        place,
        _edit.typed ?? _edit.cell?.text ?? '',
        from: current?.$2,
        revision: current?.$1 ?? _edit.from,
      ) {
    refusal = _shown == null ? '$error' : '$error: $_shown';
  }
  RowPlace get at => (table: place.owner, row: place.row!);
  String get field => place.field!;
  BridgeCell? get conflict => from as BridgeCell?;
  bool get gone => _edit.whole && conflict == null;
  bool get picked => _edit.kind == .select || _edit.kind == .link;
  bool get showStored => picked || formula != null;
  String? get formula =>
      _edit.found && conflict?.kind == .empty && text.trimLeft().startsWith('=')
      ? text
      : null;

  Object? get _shown => switch (conflict?.kind) {
    .empty => 'empty',
    .text || .date => conflict!.text,
    .number => conflict!.number,
    .checkbox => conflict!.checked,
    _ => null,
  };

  String get message => refusal!;

  bool canRetry(BridgeField field) =>
      (!_edit.whole || field.kind == _edit.kind) &&
      (conflict == null || (picked || _shown != null) && fits(field, conflict));
}

class PendingValue(
  final BridgeCell? cell,
  var Future<BridgeApplied?> Function(int version)? _write,
  var int? from,
  final String? typed,
  BridgeField? definition,
) {
  bool get whole => from != null;
  final kind = definition?.kind ?? FieldKind.text;
  final found = definition?.found ?? false;
  int? _revision;
  CellRefusal? _refused;
  PendingValue? _before;
  PendingValue? _unsaved;

  PendingValue? get _stored => _revision == null ? _before : this;
}

class PendingValues(
  final bool Function() _keeps,
  final Future<int> Function() readRevision,
  final Future<(int, BridgeCell)?> Function(RowPlace, String) _read,
  final Future<T> Function<T>(Future<T> Function() work) _turn,
  final void Function(Future<void>) _track,
) extends ChangeNotifier {
  final _rows = <RowPlace, Map<String, PendingValue>>{};
  final _uploads = <(RowPlace, String), List<PendingUpload>>{};
  final _copying = <String, Future<void>>{};
  final _readAt = Expando<int>();
  int latest = 1;
  int version(Object? item) => item == null ? latest : _readAt[item] ?? latest;
  DraftTarget editing(DraftKey id, Object source) =>
      (id: id, pending: this, version: version(source));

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
        final value? when value._refused?.showStored != true => value.cell,
        _ => cellOf(row, field),
      };

  CellRefusal? refusal(String table, String row, String field) =>
      _rows[(table: table, row: row)]?[field]?._refused;

  final drafts = <UnsentText>{};

  Iterable<UnsentText> get refused => drafts.where((d) => d.refusal != null);

  UnsentText? refusedAt(DraftKey place) => refused
      .where((d) => d.place == place && d.target is! NewCard)
      .firstOrNull;

  UnsentText? draft(NewCard? row, String field) =>
      row == null || row.created != null
      ? null
      : drafts
            .where((d) => d.target == row && d.place.field == field)
            .firstOrNull;

  void title(NewCard row, BridgeField field, String text) {
    final id = field.id;
    if (draft(row, id) case final held?) {
      held.text = text;
      if (held.refusal != null) notifyListeners();
      return;
    }
    final data = row.data;
    final from = row.cells[id] ?? emptyValue;
    final version = latest;
    final entry = UnsentText(draftAt(data.block, field: id), text, target: row);
    send(entry, row.id, row.create, (id) async {
      if (entry.text != (from.text ?? '')) {
        await data.saveTyped(id!, field, entry.text, version, inTurn: true);
      }
    });
  }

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
        await _turn(() async {
          final target = await creating;
          created = true;
          await write(target);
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
    if (!drafts.remove(draft)) return;
    if (draft is CellRefusal) {
      _put(draft.at, draft.field, draft._edit._stored);
    } else {
      notifyListeners();
    }
  }

  Map<Object, String> get refusals => {
    for (final draft in refused) draft._attempt: draft.refusal!,
  };

  Future<void> add(
    RowPlace at,
    String field,
    PendingValue value, {
    bool inTurn = false,
  }) {
    final before = _rows[at]?[field];
    value._before = before?._stored;
    if (!value.whole && before != value && before?._revision == null) {
      value._unsaved = before;
    }
    final again = value._refused != null;
    if (before?._refused case final old?) drafts.remove(old);
    value._refused = null;
    _put(at, field, value);
    Future<void> save() async {
      try {
        await _save(value);
        final last = _rows[at]?[field];
        last == value
            ? _put(at, field, value._stored)
            : last?._before = value._stored;
      } on Object catch (error) {
        final conflict = value.whole && _rows[at]?[field] == value
            ? await _read(at, field).onError((_, _) => null)
            : null;
        final last = _rows[at]?[field] == value;
        final keeps =
            value.whole || again || value._unsaved != null || _keeps();
        if (keeps) {
          value._refused = CellRefusal(
            draftAt(at.table, row: at.row, field: field),
            error,
            value,
            conflict,
          );
          if (last) drafts.add(value._refused!);
        }
        if (last) _put(at, field, keeps ? value : value._stored);
        if (!again && !value.whole && !(last && keeps)) rethrow;
      }
    }

    return inTurn ? save() : _turn(save);
  }

  Future<void> _save(PendingValue value) async {
    if (value._unsaved case final earlier? when earlier._refused != null) {
      await _save(earlier);
      value._before = earlier._stored;
    }
    value._unsaved = null;
    final revision = (await value._write!(value.from ?? 0))?.revision ?? 0;
    value
      .._write = null
      .._refused = null;
    if (revision == 0) return;
    value
      .._revision = revision
      .._before = null;
  }

  Future<void> tryAgain(CellRefusal seen) => Future.wait([
    for (final why in drafts.whereType<CellRefusal>().toList())
      if (!why._edit.whole || why == seen)
        add(why.at, why.field, why._edit..from = why.revision),
  ]);

  void discard(RowPlace at, String field) {
    if (_rows[at]?[field]?._refused case final why?) discardDraft(why);
  }

  void discardSeen(Map<Object, String> seen) {
    for (final draft in refused.toList()) {
      if (seen[draft._attempt] == draft.refusal) discardDraft(draft);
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

  void note(int revision, Iterable<Object> items) {
    if (revision > latest) latest = revision;
    for (final item in items) {
      _readAt[item] = revision;
    }
  }

  void read(BridgeAnswer answer) => note(answer.revision, [
    ...answer.pages,
    ...answer.tables,
    ...answer.views,
    ...answer.lines,
    ...?answer.database?.fields,
    ...answer.rows,
    for (final group in answer.groups) ...group.rows,
    for (final sub in answer.subs)
      for (final cell in sub.cells) ...cell.rows,
  ]);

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
