import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../agent/delimited_text.dart';
import '../editing/first_letters.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/media.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/paste_keys.dart';
import '../text.dart';
import '../theme/theme.dart';
import 'ai_value.dart';
import 'cell_values.dart';
import 'field_rules.dart';
import 'file_cells.dart';
import 'lookup.dart';
import 'media_block.dart';
import 'pending_values.dart';
import 'paste.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'value_picker.dart';

class _Pick() {
  KeyEventResult Function(KeyEvent)? keys;
  List<KeyEvent>? navigation = [];
}

class CellSelection({
  required final BridgeRow? Function(int index) rowAt,
  required final int Function() rowCount,
  required final List<BridgeField> Function() fields,
  required final TableData? Function(BridgeRow row) dataOf,
  required final Future<void> Function(
    BridgeRow row,
    BridgeField field,
    String text,
  )
  typeFound,
  required final void Function(int row, int field) reveal,
  required final VoidCallback leave,
  required final void Function(String problem) report,
  required final Future<void> Function(BridgeMedia file) save,
  required final bool Function(KeyEvent event, Command command) pressed,
  required final bool Function() hasNew,
  required final TextEditingController? Function() naming,
  required final void Function(String? row, int field) insertBelow,
  required final PendingValues pending,
  required final String Function() table,
  required final Future<String?> Function(UnsentText entry, int? next) saveNew,
  required final void Function(String row) removeRow,
  required final void Function(String row, {bool aside}) openRow,
  required final void Function(BridgeRow row) openAgent,
  final String? Function(int row)? keyAt,
  final BridgeField? Function(BridgeRow row, BridgeField column) fieldIn =
      _same,
  final bool Function(BridgeRow row, BridgeField column)? absent,
}) extends ChangeNotifier {
  this {
    _letters = FirstLetters(focus: cellsFocus, onText: _opens);
    editFocus.addListener(() {
      if (!editFocus.hasFocus && editing) commit(stay: false);
    });
    cellsFocus.addListener(() {
      final now =
          cellsFocus.hasPrimaryFocus &&
          HardwareKeyboard.instance.logicalKeysPressed.isNotEmpty;
      if (now == _entered) return;
      _entered = now;
      if (selected == null) _moved();
    });
  }

  String? _keyAt(int row) => switch (rowAt(row)) {
    final shown? => keyAt?.call(row) ?? rowKey(shown),
    null => null,
  };

  static BridgeField? _same(BridgeRow row, BridgeField column) => column;

  (int, int)? selected;
  var onNew = false;
  var _entered = false;
  bool get entered => _entered && selected == null;
  var editing = false;

  _Pick? _pick;
  bool get picking => _pick != null;

  var explaining = false;
  final pickText = EntryText();

  KeyEventResult? Function(KeyEvent event)? rangeKeys;

  VoidCallback? onPlaced;

  String? _rowId;
  String? _fieldId;

  (BridgeRow, BridgeField, BridgeCell?)? _edited;
  final edit = EntryText();
  late final editFocus = FocusNode(
    debugLabel: 'Cell editor',
    onKeyEvent: _editKey,
  );
  late final cellsFocus = FocusNode(
    debugLabel: 'Table cells',
    onKeyEvent: _cellKey,
  );
  late final FirstLetters _letters;

  final _editorKey = GlobalKey(debugLabel: 'Cell editor');

  String? error;

  NumberFormat numbers = .decimalPattern('en_US');
  String days = 'en_US';

  var _disposed = false;

  (BridgeRow, BridgeField, BridgeCell?)? get target {
    final (row, field) = selected ?? (-1, -1);
    final all = fields();
    final read = rowAt(row);
    if (read == null || field < 0 || field >= all.length) return null;
    final native = fieldIn(read, all[field]);
    if (native == null) return null;
    return (read, native, dataOf(read)?.shown(read, native.id));
  }

  BridgeRow? get _selectedRow => switch (selected) {
    (final row, _) => rowAt(row),
    null => null,
  };

  bool _explain() {
    final (_, at) = selected!;
    final (row, all) = (_selectedRow, fields());
    if (row == null || at >= all.length) return false;
    if (!(absent?.call(row, all[at]) ?? false)) return false;
    explaining = true;
    _changed();
    return true;
  }

  void closeExplained({bool stay = true}) {
    if (!explaining) return;
    explaining = false;
    _changed();
    if (stay) cellsFocus.requestFocus();
  }

  Decoration? mark(BuildContext context, int row, int field) {
    if (selected != (row, field)) return null;
    final accent = context.ws.accent;
    return editing
        ? BoxDecoration(border: .all(color: accent, width: 2))
        : BoxDecoration(
            color: accent.withValues(alpha: 0.06),
            border: .all(color: accent.withValues(alpha: 0.45), width: 2),
          );
  }

  void put(int row, int field) {
    _place(row, field);
    _moved();
  }

  void refuse(String problem) {
    error = problem;
    _changed();
  }

  void select(int row, int field) {
    leavePick();
    if (editing && !commit(stay: false)) return;
    _select(row, field);
  }

  void tap(int row, int field) {
    if (picking && selected == (row, field)) return;
    leavePick();
    if (editing && selected == (row, field)) return;
    if (editing && !commit(stay: false)) return;
    final again = selected == (row, field);
    _place(row, field);
    cellsFocus.requestFocus();
    _moved();
    final target = this.target;
    if (target == null) {
      _explain();
      return;
    }
    final (read, column, cell) = target;
    if (column.kind == .checkbox) {
      _toggle(target);
    } else if (again) {
      _open();
    }
  }

  void enter(int row, int field) {
    select(row, field);
    cellsFocus.requestFocus();
    _open();
  }

  void _open() {
    if (target case (final row, final field, final cell)) {
      if (field.kind.picked) return _startPick('');
      if (!field.kind.typed) return;
      final held = pending.refusal(row.table ?? table(), row.id, field.id);
      _startEdit(
        cell == null && held?.formula != null
            ? held!.formula!
            : typedText(field, cell, numbers),
      );
    }
  }

  List<BridgeMedia> get pickedFiles => switch (target) {
    (_, _, final cell?) => cell.files,
    _ => const [],
  };

  Future<void> addFiles(int row, int field, List<MediaSource> sources) {
    final all = fields();
    final read = rowAt(row);
    if (read == null || field >= all.length) return Future.value();
    final native = fieldIn(read, all[field]);
    if (native == null) return Future.value();
    return _addFiles(read, native, sources);
  }

  Future<void> _addFiles(
    BridgeRow row,
    BridgeField field,
    List<MediaSource> sources,
  ) async => field.kind == .file
      ? await dataOf(row)?.addFiles(row.id, field.id, sources)
      : null;

  Future<void> addPickedFiles() async {
    final target = this.target;
    closePick();
    if (target == null) return;
    final (row, field, _) = target;
    await _addFiles(row, field, await MediaPlatform.pickFiles());
  }

  void removeFile(int index) {
    if (target case (final row, final field, final cell?)
        when index < cell.files.length) {
      dataOf(row)?.removeFile(row.id, field.id, cell.files, index);
    }
  }

  Future<void> pasteFiles(
    (BridgeRow, BridgeField, BridgeCell?) target,
    Pasted pasted,
  ) async {
    final sources = [
      ...await sourcesOfPaths(pasted.files, report),
      if (pasted.files.isEmpty && pasted.image != null)
        MediaSource.bytes('Pasted image.png', pasted.image!),
    ];
    await _addFiles(target.$1, target.$2, sources);
  }

  BridgeField? get picked => picking ? target?.$2 : null;

  String? _openedDay;

  void _startPick(String typed) {
    _openedDay = null;
    final edited = typed.isNotEmpty;
    final (row, field) = selected!;
    reveal(row, field);
    _edited = target;
    if (_edited case (_, final column, final cell) when column.kind == .date) {
      final shown = dataOf(_selectedRow!)?.shownDay(cell) ?? '';
      _openedDay = shown;
      if (typed.isEmpty) typed = shown;
    }
    pickText.begin(typed, edited: edited);
    final pick = _pick = _Pick();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_disposed || _pick != pick) return;
      final navigation = pick.navigation!;
      pick.navigation = null;
      if (navigation.isEmpty ||
          pick.keys == null ||
          !cellsFocus.hasPrimaryFocus) {
        return;
      }
      final current = target;
      if (current != null &&
          current.$1.table == _edited?.$1.table &&
          current.$1.id == _edited?.$1.id &&
          current.$2.id == _edited?.$2.id &&
          current.$2.kind == _edited?.$2.kind) {
        for (final event in navigation) {
          if (_pick != pick) break;
          pick.keys?.call(event);
        }
      }
    });
    _changed();
  }

  bool enterDay({bool stay = true, bool confirm = false}) {
    if (_edited case (final row, final field, _)) {
      final data = dataOf(row);
      if (pickText.text == _openedDay &&
          (!confirm || _openedDay != data?.shownDay(target?.$3))) {
        closePick(stay: stay);
        return true;
      }
      final problem = data?.enterDay(
        row,
        field,
        pickText,
        from: pending.version(row),
        confirm: confirm,
        onFound: (typed) => _type(row, field, typed),
      );
      if (problem != null) {
        error = problem;
        _changed();
        return false;
      }
    }
    closePick(stay: stay);
    return true;
  }

  void leavePick() {
    if (picked?.kind == .date && enterDay(stay: false)) return;
    closePick(stay: false);
  }

  void closePick({bool stay = true}) {
    if (!picking) return;
    _pick = null;
    _edited = null;
    error = null;
    _changed();
    if (stay) cellsFocus.requestFocus();
  }

  void tabFromPick(bool back) {
    if (picked?.kind == .date && !enterDay()) return;
    closePick();
    _tab(back: back);
  }

  void _place(int row, int field) {
    onNew = hasNew() && row == rowCount();
    if (!onNew) _following = null;
    selected = (row, field);
    onPlaced?.call();
    explaining = false;
    error = null;
    _rowId = _keyAt(row);
    final all = fields();
    _fieldId = field < all.length ? all[field].id : null;
  }

  void relocate(int? Function(String row) rowIndex) {
    final (row, _) = selected ?? (-1, -1);
    if (row < 0 || _relocating) return;
    _relocating = true;
    try {
      _relocate(row, rowIndex);
    } finally {
      _relocating = false;
    }
  }

  var _relocating = false;

  void _relocate(int row, int? Function(String row) rowIndex) {
    if (onNew) {
      final at = fields().indexWhere((field) => field.id == _fieldId);
      if (at < 0) {
        keepDraft('The field is gone.');
        return clear();
      }
      if (!hasNew()) {
        selected = (row, at);
        finish();
        return clear();
      }
      selected = (rowCount(), at);
      return;
    }
    _rowId ??= _keyAt(row);
    final (rowId, fieldId) = (_rowId, _fieldId);
    if (rowId == null || fieldId == null) return;
    final at = fields().indexWhere((shown) => shown.id == fieldId);
    final found = rowIndex(rowId);
    if (at >= 0 && found != null) {
      if ((found, at) == selected) {
        if (picked?.kind == .date &&
            pickText.text == _openedDay &&
            dataOf(_selectedRow!)?.shownDay(target?.$3) != _openedDay) {
          closePick();
        }
        return;
      }
      selected = (found, at);
      explaining = false;
      if (picking && !(picked?.several ?? false)) {
        leavePick();
        cellsFocus.requestFocus();
      }
      _changed();
      return;
    }
    final unread = found == null && rowAt(row) == null && row < rowCount();
    if (at >= 0 && unread) return;
    if (at < 0) {
      keepDraft('The field is gone.');
    } else if (editing && !commit(stay: false)) {
      keepDraft('$error The row is gone.');
    }
    clear();
  }

  void keepDraft(String reason) {
    final date = picking && _openedDay != null;
    if (!editing && !date) return;
    final draft = date ? pickText : edit;
    if (!draft.edited) return;
    final held = onNew
        ? (_entry..text = draft.text)
        : UnsentText(
            draftAt(
              _edited?.$1.table ?? table(),
              row: _edited?.$1.id,
              field: _edited?.$2.id ?? _fieldId,
            ),
            draft.text,
            revision: pending.version(_edited?.$1),
          );
    pending.keep(held..refusal = reason);
    report(reason);
  }

  void clear() {
    if (editing) editVersion++;
    _following = null;
    onNew = false;
    selected = null;
    onPlaced?.call();
    editing = false;
    _pick = null;
    explaining = false;
    _edited = null;
    error = null;
    _changed();
  }

  bool finish() =>
      (picked?.kind != .date || enterDay(stay: false)) &&
      (!editing || commit(stay: false));

  void _startEdit(String text) {
    editVersion++;
    _edited = target;
    if (onNew) edit.begin(text, edited: text.isNotEmpty);
    if (_edited case (_, final field, final cell)) {
      edit.begin(text, edited: text != typedText(field, cell, numbers));
    }
    final (row, field) = selected!;
    reveal(row, field);
    editing = true;
    error = null;
    _changed();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_disposed && editing) editFocus.requestFocus();
    });
  }

  PendingRow? _following;
  Future<String?>? get following => _following?.id;
  late UnsentText _entry;
  int editVersion = 0;

  UnsentText? get refused => onNew && !editing && _following == null
      ? pending.refusedAt(draftAt(table(), field: _fieldId))
      : null;

  bool commit({required bool stay, int? next}) {
    final target = _edited;
    if (onNew && edit.text.trim().isNotEmpty) {
      final entry = _entry..text = edit.text;
      final row = entry.target ??= PendingRow();
      pending.drafts.add(entry);
      final saving = saveNew(entry, next).then(
        (row) {
          pending.drafts.remove(entry);
          return row;
        },
        onError: (Object problem) {
          entry.refusal = '$problem';
          pending.keep(entry);
          _changed();
          return null;
        },
      );
      if (entry.revision == null) row.id = saving;
      if (next != null) _following = row;
    }
    if (next == null) _following = null;
    if (target == null || !edit.edited) {
      _endEdit(stay: stay);
      return true;
    }
    final (row, field, _) = target;
    final typed = edit.text;
    if (field.found) {
      _type(row, field, typed, retry: stay);
      _endEdit(stay: stay);
      return true;
    }
    final cell = typedValue(field, typed, numbers, days);
    if (cell == null) {
      error = misfit(field.kind, typed);
      _changed();
      if (stay) editFocus.requestFocus();
      return false;
    }
    dataOf(row)
        ?.saveTyped(row.id, field, typed, pending.version(row), value: cell)
        .ignore();
    _endEdit(stay: stay);
    return true;
  }

  void _type(
    BridgeRow row,
    BridgeField field,
    String typed, {
    bool retry = false,
  }) {
    final origin = retry ? selected : null;
    final inputs = dataOf(row)?.views.state.pendingPlacementsDropped;
    final before = inputs?.value;
    final at = (rowKey(row), field.id);
    typeFound(row, field, typed).then(
      (_) {},
      onError: (Object problem) {
        final refusal = 'Liquid did not write “$typed”: $problem';
        if (_disposed) return report(refusal);
        if (origin case (final r, final c)
            when inputs?.value == before &&
                cellsFocus.hasFocus &&
                !editing &&
                !picking &&
                _keyAt(r) == at.$1 &&
                fields().elementAtOrNull(c)?.id == at.$2) {
          _select(r, c);
        }
        refuse(refusal);
      },
    );
  }

  bool pasteIntoEmpty(Pasted read, {required bool plain}) {
    final text = read.text ?? '';
    final rows = readDelimited(text, '\t').rows;
    if (rows.length > 1 ||
        rows.isNotEmpty && rows.first.length > 1 ||
        !plain &&
            RegExp(
                  r'<t[dh]\b',
                  caseSensitive: false,
                ).allMatches(read.html ?? '').length >
                1) {
      _endEdit(stay: true);
      return true;
    }
    edit.value = textAtEnd(rows.isEmpty ? text : rows.single.single);
    return false;
  }

  void _endEdit({required bool stay}) {
    editing = false;
    _edited = null;
    error = null;
    _changed();
    if (stay) cellsFocus.requestFocus();
  }

  void _toggle((BridgeRow, BridgeField, BridgeCell?) target) {
    final (row, field, cell) = target;
    _write(row, field, checkedValue(!(cell?.checked ?? false)));
  }

  void _write(BridgeRow row, BridgeField field, BridgeCell cell) {
    if (field.kind.rules.entry == .shown &&
        (field.kind != .agent || cell.kind != .empty)) {
      return;
    }
    dataOf(row)?.replace(row, field.id, cell).ignore();
  }

  KeyEventResult _editKey(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !edit.value.composing.isCollapsed) {
      return .ignored;
    }
    if (edit.text.isEmpty && (isPaste(event) || isPlainPaste(event))) {
      return rangeKeys?.call(event) ?? .ignored;
    }
    switch (event.logicalKey) {
      case .enter || .numpadEnter:
        if (event is! KeyRepeatEvent &&
            commit(stay: true) &&
            selected != null &&
            hasNew()) {
          if (pressed(event, .insertRowBelow)) {
            _insert();
          } else {
            _move(1, 0);
          }
        }
      case .tab:
        final back = HardwareKeyboard.instance.isShiftPressed;
        final next = onNew ? selected!.$2 + (back ? -1 : 1) : null;
        if (commit(stay: true, next: next)) _tab(back: back);
      case .escape:
        if (_edited case (final row, final field, _)) {
          final at = (table: row.table ?? table(), row: row.id);
          if (pending.refusal(at.table, at.row, field.id)?.formula != null) {
            pending.discard(at, field.id);
          }
        }
        editVersion++;
        _endEdit(stay: true);
      default:
        return .ignored;
    }
    return .handled;
  }

  KeyEventResult _cellKey(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !cellsFocus.hasPrimaryFocus) return .ignored;
    final keys = HardwareKeyboard.instance;
    if ((editing || picking) && (keys.isControlPressed || keys.isMetaPressed)) {
      return .ignored;
    }
    if (_pick case final pick?) {
      if (pick.keys?.call(event) == .handled) return .handled;
      if (pick.keys == null) {
        switch (event.logicalKey) {
          case .escape:
            closePick();
            return .handled;
          case .tab:
            tabFromPick(keys.isShiftPressed);
            return .handled;
          case .arrowDown || .arrowUp || .home || .end
              when !keys.isShiftPressed && !keys.isAltPressed:
            pick.navigation?.add(event);
            return .handled;
        }
      }
      final result = beforeFrame(pickText, event);
      if (result == .handled) pick.navigation?.clear();
      return result;
    }
    if (editing) {
      if (_editKey(editFocus, event) == .handled) {
        return .handled;
      }
      return beforeFrame(edit, event);
    }
    if (_letters.takes(event)) return .skipRemainingHandlers;
    if (event.logicalKey != .arrowLeft &&
        event.logicalKey != .arrowRight &&
        (pressed(event, .goBack) || pressed(event, .goForward))) {
      return .ignored;
    }
    if (rangeKeys?.call(event) case final done?) return done;
    if (event is KeyRepeatEvent &&
        (event.logicalKey == .enter || event.logicalKey == .numpadEnter)) {
      return .handled;
    }
    if (_emptyGrid && event.logicalKey != .tab) _select(0, 0);
    if ((selected, event.logicalKey)
        case (
          null,
          .arrowUp ||
              .arrowDown ||
              .arrowLeft ||
              .arrowRight ||
              .enter ||
              .numpadEnter,
        )
        when rowCount() > 0 && fields().isNotEmpty) {
      final left = _rowId;
      final field = fields().indexWhere((shown) => shown.id == _fieldId);
      final rows = Iterable<int>.generate(left == null ? 0 : rowCount());
      final row = rows.where((row) => _keyAt(row) == left).firstOrNull;
      _select(row ?? 0, math.max(0, field));
      return .handled;
    }
    final row = _selectedRow;
    if (row == null && !onNew || fields().isEmpty) return .ignored;
    final target = this.target;
    final (field, cell) = (target?.$2, target?.$3);
    final edits = field?.kind.typed ?? false;
    final picks = field?.kind.picked ?? false;
    if (pressed(event, .insertRowBelow)) {
      if (event is! KeyRepeatEvent) _insert();
      return .handled;
    }
    final column = fields().elementAtOrNull(selected!.$2);
    if (row != null &&
        column != null &&
        (column.kind == .id || column.id == fields().title?.id) &&
        field?.kind != .checkbox &&
        pressed(event, .openRow)) {
      if (event is! KeyRepeatEvent) openRow(rowKey(row));
      return .handled;
    }
    if (row != null && pressed(event, .openRowInNewTab)) {
      if (event is! KeyRepeatEvent) openRow(rowKey(row), aside: true);
      return .handled;
    }
    if (row != null && pressed(event, .deleteRow)) {
      if (event is! KeyRepeatEvent) removeRow(_keyAt(selected!.$1)!);
      return .handled;
    }
    switch (event.logicalKey) {
      case .arrowUp:
        _move(-1, 0);
      case .arrowDown:
        _move(1, 0);
      case .arrowLeft:
        _move(0, -1);
      case .arrowRight:
        _move(0, 1);
      case .tab:
        _tab(back: keys.isShiftPressed);
      case .enter || .numpadEnter || .f2 when onNew:
        _opens('');
      case .enter || .numpadEnter when edits || picks:
        _open();
      case .enter || .numpadEnter when field?.kind == .agent:
        if (event is! KeyRepeatEvent) openAgent(row!);
      case .enter || .numpadEnter when field == null:
        if (!_explain()) return .ignored;
      case .escape:
        _entered = true;
        clear();
        leave();
      case .space when field?.kind == .checkbox:
        if (event is! KeyRepeatEvent) _toggle(target!);
      case .backspace || .delete:
        if (field != null && cell != null && cell.kind != .empty) {
          _write(row!, field, emptyValue);
        }
      default:
        final typed = event.character;
        if (typed == null ||
            !printableKey(typed) ||
            keys.isControlPressed ||
            keys.isMetaPressed) {
          return .ignored;
        }
        return _opens(typed) ? .handled : .ignored;
    }
    return .handled;
  }

  void _insert() {
    final (row, field) = (_rowId, selected!.$2);
    if (hasNew()) clear();
    insertBelow(row, field);
  }

  bool get _emptyGrid =>
      selected == null && hasNew() && rowCount() == 0 && fields().isNotEmpty;

  bool _opens(String typed) {
    final input = naming() ?? (editing ? edit : null);
    if (input != null) {
      input.value = textAtEnd(input.text + typed);
      return true;
    }
    if (_emptyGrid) _select(0, 0);
    if (onNew) {
      final kind = fields()[selected!.$2].kind;
      if (!kind.typed && kind != .date && kind != .select) return false;
      final draft = typed.isEmpty ? refused : null;
      if (draft != null) pending.drafts.remove(draft);
      _entry = UnsentText(
        draftAt(table(), field: _fieldId),
        draft?.text ?? typed,
        target: draft?.target ?? _following,
        revision: _following == null ? draft?.revision : pending.latest,
      );
      _startEdit(_entry.text);
      if (draft != null) refuse(draft.refusal!);
      return true;
    }
    final field = target?.$2;
    if (field == null || picking) return false;
    if (field.kind.typed || field.found && field.kind == .checkbox) {
      _startEdit(typed);
    } else if (field.kind.picked) {
      _startPick(typed);
    } else {
      return false;
    }
    return true;
  }

  void _move(int rows, int columns) {
    final (row, field) = selected!;
    _select(
      (row + rows).clamp(0, math.max(0, rowCount() - (hasNew() ? 0 : 1))),
      (field + columns).clamp(0, math.max(0, fields().length - 1)),
    );
  }

  void _tab({required bool back}) {
    final (row, field) = selected!;
    final width = fields().length;
    var (next, at) = (row, field + (back ? -1 : 1));
    if (at >= width && onNew && _following != null) {
      _following = null;
      return _select(row, 0);
    }
    if (at >= width) (next, at) = (row + 1, 0);
    if (at < 0) (next, at) = (row - 1, width - 1);
    if (next < 0 || next >= rowCount() + (hasNew() ? 1 : 0)) {
      _following = null;
      return;
    }
    _select(next, at);
  }

  void _select(int row, int field) {
    _place(row, field);
    _moved();
    reveal(row, field);
  }

  Widget editor(BuildContext context, BridgeField field) => Align(
    key: const Key('cell editor'),
    alignment: .centerLeft,
    child: Semantics(
      label: titled(field.name),
      child: TextField(
        key: _editorKey,
        controller: edit,
        focusNode: editFocus,
        selectAllOnFocus: false,
        textAlign: field.kind == .number ? .right : .start,
        style: uiStyle(context.ws.text),
        decoration: const .collapsed(hintText: null),
      ),
    ),
  );

  bool get movedOnly => _movedOnly;
  var _movedOnly = false;

  void _moved() {
    _movedOnly = true;
    if (!_disposed) notifyListeners();
    _movedOnly = false;
  }

  void _changed() {
    _movedOnly = false;
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    edit.dispose();
    pickText.dispose();
    editFocus.dispose();
    _letters.dispose();
    cellsFocus.dispose();
    super.dispose();
  }
}

class const PickedCell({
  super.key,
  required final CellSelection cells,
  required final void Function(RenderObject cell) onPlaced,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<PickedCell> createState() => _PickedCellState();
}

class _PickedCellState() extends State<PickedCell> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (context.findRenderObject() case final cell? when mounted) {
        widget.onPlaced(cell);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final cells = widget.cells;
    final target = cells.target;
    final pick = cells._pick;
    if (pick == null || target == null) return widget.child;
    final (row, field, _) = target;
    if (field.kind == .file) {
      final files = cells.pickedFiles;
      return AnchoredMenu(
        height: FilesPicker.heightFor(files.length),
        onClose: cells.leavePick,
        menu: (context) => FilesPicker(
          key: ObjectKey(pick),
          files: cells.pickedFiles,
          onSave: (file) => unawaited(cells.save(file)),
          onRemove: cells.removeFile,
          onAdd: () => unawaited(cells.addPickedFiles()),
          onClose: cells.closePick,
          onTab: cells.tabFromPick,
          onKeys: (keys) => pick.keys = keys,
        ),
        child: widget.child,
      );
    }
    final data = cells.dataOf(row);
    if (data == null) return widget.child;
    final mark = markOn(row, field.id);
    return AnchoredMenu(
      height: ValuePicker.heightFor(field, mark),
      onClose: cells.leavePick,
      menu: (_) => ValuePicker(
        key: ObjectKey(pick),
        version: cells.pending.version(cells._edited?.$1),
        data: data,
        row: row,
        field: field,
        mark: mark,
        text: cells.pickText,
        onEnter: (_, _) => cells.enterDay(confirm: true),
        onClose: cells.closePick,
        onTab: cells.tabFromPick,
        onKeys: (keys) => pick.keys = keys,
      ),
      child: TextFieldTapRegion(child: widget.child),
    );
  }
}
