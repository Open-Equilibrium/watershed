import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../editing/first_letters.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/media.dart';
import '../rust/third_party/liquid_core.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import 'ai_value.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'file_cells.dart';
import 'lookup.dart';
import 'media_block.dart';
import 'paste.dart';
import 'same_content.dart';
import 'table_cells.dart';
import 'table_data.dart';

class CellSelection({
  required final BridgeRow? Function(int index) rowAt,
  required final BridgeRow? Function(String id) rowNamed,
  required final int Function() rowCount,
  required final List<BridgeField> Function() fields,
  required final Future<void> Function(
    BridgeRow row,
    BridgeField field,
    BridgeCell cell,
  )
  write,
  required final Future<void> Function(
    BridgeRow row,
    BridgeField field,
    String text,
  )
  typeFound,
  required final void Function(int row, int field) reveal,
  required final VoidCallback leave,
  required final void Function(String problem) report,
  required final Future<String> Function(
    BridgeRow row,
    BridgeField field,
    String name,
    int color,
  )
  addOption,
  required final Future<List<BridgeMedia>> Function(
    List<MediaSource> sources,
    void Function(int at, int written) progress,
  )
  attach,
  required final Future<void> Function(BridgeMedia file) save,
  required final bool Function(KeyEvent event, Command command) pressed,
  required final void Function(String row) insertBelow,
  required final void Function(String row) removeRow,
  required final void Function(String row, {bool aside}) openRow,
  required final void Function(BridgeRow row) openAgent,
  required final Widget Function(
    BridgeField field,
    BridgeRow row,
    VoidCallback done,
  )
  linkMenu,
  required final Widget Function(
    BridgeField field,
    BridgeRow row,
    CellSelection cells,
  )
  valuesMenu,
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
  }

  String? _keyAt(int row) => switch (rowAt(row)) {
    final shown? => keyAt?.call(row) ?? rowKey(shown),
    null => null,
  };

  static BridgeField? _same(BridgeRow row, BridgeField column) => column;

  (int, int)? selected;
  var editing = false;

  var picking = false;

  var explaining = false;
  final pickText = TextEditingController();

  KeyEventResult Function(KeyEvent event)? pickKeys;

  KeyEventResult? Function(KeyEvent event)? rangeKeys;

  VoidCallback? onPlaced;

  String? _rowId;
  String? _fieldId;

  (BridgeRow, BridgeField, BridgeCell?)? _edited;
  final edit = TextEditingController();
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

  final _ticks = <(String, String), bool>{};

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
    final value = read.cells
        .where((cell) => cell.field == native.id)
        .firstOrNull
        ?.value;
    return (read, native, value);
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

  void closeExplained() {
    if (!explaining) return;
    explaining = false;
    _changed();
    cellsFocus.requestFocus();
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
    closePick(stay: false);
    if (editing && !commit(stay: false)) return;
    _select(row, field);
  }

  void tap(int row, int field) {
    if (picking && selected == (row, field)) return;
    closePick(stay: false);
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
      _toggle(read, column, cell);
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
      if (_picks(field.kind)) return _startPick('');
      if (!_edits(field.kind)) return;
      _startEdit(
        _unwritten[(rowKey(row), field.id)]?.text ??
            typedText(field, cell, numbers),
      );
    }
  }

  static bool _picks(FieldKind kind) =>
      kind == .select || kind == .date || kind == .file || kind == .link;

  BridgeRow? get pickedRow => target?.$1;

  List<BridgeMedia> get pickedFiles => switch (target) {
    (final row, final field, final cell?) when cell.kind == .files =>
      _written[(rowKey(row), field.id)] ?? cell.files,
    _ => const [],
  };

  Future<void> addFiles(int row, int field, List<MediaSource> sources) {
    final all = fields();
    final read = rowAt(row);
    if (read == null || field >= all.length) return Future.value();
    final native = fieldIn(read, all[field]);
    if (native == null) return Future.value();
    return _queue(rowKey(read), native.id, sources);
  }

  Future<void> _queue(String row, String field, List<MediaSource> sources) {
    final done = _adding.then((_) => _addFiles(row, field, sources));
    _adding = done.then<void>((_) {}, onError: (Object _) {});
    return done;
  }

  Future<void> _adding = Future.value();

  final _written = <(String, String), List<BridgeMedia>>{};
  final _unwritten = <(String, String), ({String text, BridgeCell? over})>{};

  final _uploads = <(String, String), List<PendingUpload>>{};

  List<PendingUpload> uploadsOf(String row, String field) =>
      _uploads[(row, field)] ?? const [];

  Future<void> _addFiles(
    String rowId,
    String fieldId,
    List<MediaSource> sources,
  ) async {
    final read = rowNamed(rowId);
    final column = read == null
        ? null
        : [for (final shown in fields()) ?fieldIn(read, shown)].byId(fieldId);
    if (read == null ||
        column == null ||
        column.kind != .file ||
        sources.isEmpty) {
      return;
    }
    final key = (rowId, column.id);
    List<BridgeMedia> filesOf(BridgeRow row) {
      final shown = [
        ...?row.cells
            .where((cell) => cell.field == column.id)
            .firstOrNull
            ?.value
            .files,
      ];
      final written = _written[key];
      if (written == null) return shown;
      if (_sameFiles(shown, written)) _written.remove(key);
      return written;
    }

    String full() => 'A cell holds at most $maxCellFiles files.';
    if (filesOf(read).length + sources.length > maxCellFiles) {
      report(full());
      return;
    }
    final pending = [
      for (final source in sources)
        PendingUpload(source.name, source.size, null),
    ];
    _uploads[key] = pending;
    _changed();
    final List<BridgeMedia> added;
    try {
      added = await attach(
        sources,
        (at, written) => pending[at].written.value = written,
      );
    } finally {
      _uploads.remove(key);
      _changed();
    }
    if (added.isEmpty || _disposed) return;
    final now = rowNamed(rowId);
    if (now == null) {
      report(
        'Liquid did not add the files, as their row went; add them again.',
      );
      return;
    }
    final files = [...filesOf(now), ...added];
    if (files.length > maxCellFiles) {
      report(full());
      return;
    }
    _written[key] = files;
    try {
      await write(read, column, filesValue(files));
    } on Object {
      _written.remove(key);
    }
  }

  static bool _sameFiles(List<BridgeMedia> a, List<BridgeMedia> b) =>
      a.length == b.length &&
      [
        for (var at = 0; at < a.length; at++)
          a[at].attachment == b[at].attachment,
      ].every((same) => same);

  Future<void> addPickedFiles() async {
    final target = this.target;
    closePick();
    if (target == null) return;
    final (row, field, _) = target;
    final sources = await MediaPlatform.pickFiles();
    await _queue(rowKey(row), field.id, sources);
  }

  void removeFile(int index) {
    if (target case (final row, final field, final cell?)
        when cell.kind == .files && index < cell.files.length) {
      final key = (rowKey(row), field.id);
      final held = _written[key] ?? cell.files;
      if (index >= held.length) return;
      final files = [...held]..removeAt(index);
      _written[key] = files;
      write(
        row,
        field,
        files.isEmpty ? emptyValue : filesValue(files),
      ).then<void>((_) {}, onError: (Object _) => _written.remove(key));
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
    await _queue(rowKey(target.$1), target.$2.id, sources);
  }

  BridgeField? get picked => picking ? target?.$2 : null;

  void _startPick(String typed) {
    final (row, field) = selected!;
    reveal(row, field);
    if (target case (_, final column, final cell)
        when typed.isEmpty && column.kind == .date) {
      typed = _shownDay(cell);
    }
    pickText.value = TextEditingValue(
      text: typed,
      selection: .collapsed(offset: typed.length),
    );
    picking = true;
    _changed();
  }

  void pick(BridgeOption option) {
    if (target case (final row, final field, final cell)
        when cell?.kind != .select ||
            cell?.text != option.id ||
            pickedMark != null) {
      _write(row, field, textValue(.select, option.id));
    }
    closePick();
  }

  BridgeAiMark? get pickedMark => switch (target) {
    (final row, final field, _) => markOn(row, field.id),
    null => null,
  };

  void clearPick() {
    if (target case (final row, final field, _)) {
      _write(row, field, emptyValue);
    }
    closePick();
  }

  void create(String name) {
    final target = this.target;
    closePick();
    if (target == null) return;
    final (row, field, _) = target;
    addOption(
      row,
      field,
      name,
      nextColor(field),
    ).then((option) => write(row, field, textValue(.select, option))).ignore();
  }

  void pickDay(DateTime? day, {bool stay = true, bool confirm = true}) {
    if (target case (final row, final field, final cell)) {
      final stored = day == null
          ? null
          : dateInput(pickText.text, days, held: cell?.text, move: day);
      final kept = stored == null
          ? cell == null || cell.kind == .empty
          : cell?.kind == .date && cell?.text == stored;
      if (!kept || confirm && stored != null) {
        _write(
          row,
          field,
          stored == null ? emptyValue : textValue(.date, stored),
        );
      }
    }
    closePick(stay: stay);
  }

  String _shownDay(BridgeCell? cell) =>
      dateText(cell?.text ?? '', shownDays(days), editing: true);

  bool enterDay({bool stay = true, bool confirm = false}) {
    final typed = pickText.text;
    if (target case (_, _, final cell)
        when !confirm && typed.isNotEmpty && typed == _shownDay(cell)) {
      closePick(stay: stay);
      return true;
    }
    final stored = dateInput(typed, days, held: target?.$3?.text);
    final day = DateTime.tryParse(stored?.split('T').first ?? '');
    if (target case (final row, final field, _)
        when field.found && day == null && typed.trim().isNotEmpty) {
      _type(row, field, typed);
      closePick(stay: stay);
      return true;
    }
    if (typed.trim().isNotEmpty && day == null) {
      error = '“$typed” is no date.';
      _changed();
      return false;
    }
    pickDay(day, stay: stay, confirm: confirm);
    return true;
  }

  void leavePick() {
    if (picked?.kind == .date && enterDay(stay: false)) return;
    closePick(stay: false);
  }

  void closePick({bool stay = true}) {
    if (!picking) return;
    picking = false;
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
    _rowId ??= _keyAt(row);
    final (rowId, fieldId) = (_rowId, _fieldId);
    if (rowId == null || fieldId == null) return;
    final at = fields().indexWhere((shown) => shown.id == fieldId);
    final found = rowIndex(rowId);
    if (at >= 0 && found != null) {
      if ((found, at) == selected) return;
      selected = (found, at);
      explaining = false;
      if (picking && !(picked?.several ?? false)) {
        picking = false;
        error = null;
        cellsFocus.requestFocus();
      }
      _changed();
      return;
    }
    final unread = found == null && rowAt(row) == null && row < rowCount();
    if (at >= 0 && unread) return;
    if (editing && !commit(stay: false)) {
      report(
        error == null
            ? 'The edit was not kept, as its row or field is gone.'
            : '$error It was not kept, as its row or field is gone.',
      );
    }
    clear();
  }

  void clear() {
    selected = null;
    onPlaced?.call();
    editing = false;
    picking = false;
    explaining = false;
    _edited = null;
    error = null;
    _changed();
  }

  void finish() {
    if (picked?.kind == .date && !enterDay(stay: false)) {
      report('$error It was not kept, as the Table closed.');
    }
    if (editing && !commit(stay: false)) {
      report('$error It was not kept, as the Table closed.');
    }
  }

  static bool _edits(FieldKind kind) => kind == .text || kind == .number;

  void _startEdit(String text) {
    _edited = target;
    if (_edited case (final row, final field, _)) {
      _unwritten.remove((rowKey(row), field.id));
    }
    final (row, field) = selected!;
    reveal(row, field);
    edit.value = TextEditingValue(
      text: text,
      selection: .collapsed(offset: text.length),
    );
    editing = true;
    error = null;
    _changed();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_disposed && editing) editFocus.requestFocus();
    });
  }

  bool commit({required bool stay}) {
    final target = _edited;
    if (target == null) {
      _endEdit(stay: stay);
      return true;
    }
    final (row, field, before) = target;
    final typed = edit.text;
    if (field.found) {
      if (typed != typedText(field, before, numbers)) _type(row, field, typed);
      _endEdit(stay: stay);
      return true;
    }
    final BridgeCell cell;
    if (typed.trim().isEmpty) {
      cell = emptyValue;
    } else if (field.kind == .number) {
      final number = _parse(typed.trim());
      if (number == null) {
        error = '“$typed” is no number.';
        _changed();
        if (stay) editFocus.requestFocus();
        return false;
      }
      cell = numberValue(number);
    } else {
      cell = textValue(.text, typed);
    }
    if (typed != typedText(field, before, numbers)) _write(row, field, cell);
    _endEdit(stay: stay);
    return true;
  }

  void _type(BridgeRow row, BridgeField field, String typed) {
    final at = (rowKey(row), field.id);
    typeFound(row, field, typed).then(
      (_) {},
      onError: (Object problem) {
        final refusal = 'Liquid did not write “$typed”: $problem';
        if (_disposed) return report(refusal);
        final now = rowNamed(at.$1) ?? row;
        _unwritten[at] = (text: typed, over: cellOf(now, at.$2));
        refuse(refusal);
      },
    );
  }

  double? _parse(String typed) {
    try {
      final number = numbers.parse(typed).toDouble();
      return number.isFinite ? number : null;
    } on FormatException {
      return null;
    }
  }

  void _endEdit({required bool stay}) {
    editing = false;
    _edited = null;
    error = null;
    _changed();
    if (stay) cellsFocus.requestFocus();
  }

  void _toggle(BridgeRow row, BridgeField field, BridgeCell? cell) {
    final at = (rowKey(row), field.id);
    final checked = !(_ticks[at] ?? cell?.checked ?? false);
    _ticks[at] = checked;
    write(row, field, checkedValue(checked)).then(
      (_) {},
      onError: (Object _) {
        if (_ticks[at] == checked) _ticks.remove(at);
      },
    );
  }

  void _write(BridgeRow row, BridgeField field, BridgeCell cell) {
    if (field.kind == .formula ||
        field.kind.fromHistory ||
        field.kind == .id ||
        field.kind == .button ||
        field.kind == .agent && cell.kind != .empty) {
      return;
    }
    _written.remove((rowKey(row), field.id));
    write(row, field, cell).ignore();
  }

  void read(int? Function(String row) rowIndex) {
    BridgeRow? rowOf((String, String) at) => switch (rowIndex(at.$1)) {
      final index? => rowAt(index),
      null => null,
    };
    BridgeCell? shown((String, String) at) => switch (rowOf(at)) {
      final row? => cellOf(row, at.$2),
      null => null,
    };

    _ticks.removeWhere((at, checked) {
      if (rowOf(at) == null) return false;
      return (shown(at)?.checked ?? false) == checked;
    });
    _unwritten.removeWhere(
      (at, kept) =>
          rowOf(at) != null &&
          !sameContent(shown(at) ?? emptyValue, kept.over ?? emptyValue),
    );
    _written.removeWhere(
      (at, files) => _sameFiles(shown(at)?.files ?? const [], files),
    );
  }

  KeyEventResult _editKey(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !edit.value.composing.isCollapsed) {
      return .ignored;
    }
    switch (event.logicalKey) {
      case .enter || .numpadEnter:
        commit(stay: true);
      case .tab:
        if (commit(stay: true)) {
          _tab(back: HardwareKeyboard.instance.isShiftPressed);
        }
      case .escape:
        _endEdit(stay: true);
      default:
        return .ignored;
    }
    return .handled;
  }

  KeyEventResult _cellKey(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent) return .ignored;
    if (picking) {
      if (pickKeys?.call(event) == .handled) {
        return .handled;
      }
      final typed = event.character;
      if (typed == null || !_printable(typed)) return .ignored;
      pickText.value = TextEditingValue(
        text: pickText.text + typed,
        selection: .collapsed(offset: pickText.text.length + 1),
      );
      return .handled;
    }
    if (editing) {
      if (editFocus.hasFocus) return .ignored;
      if (_editKey(editFocus, event) == .handled) {
        return .handled;
      }
      final typed = event.character;
      if (typed == null || !_printable(typed)) return .ignored;
      edit.value = TextEditingValue(
        text: edit.text + typed,
        selection: .collapsed(offset: edit.text.length + 1),
      );
      return .handled;
    }
    if (!cellsFocus.hasPrimaryFocus) return .ignored;
    if (_letters.takes(event)) return .skipRemainingHandlers;
    if (rangeKeys?.call(event) case final done?) return done;
    if ((selected, _rowId, event.logicalKey) case (
      null,
      final String left,
      .arrowUp || .arrowDown || .arrowLeft || .arrowRight,
    )) {
      final field = fields().indexWhere((shown) => shown.id == _fieldId);
      final rows = Iterable<int>.generate(rowCount());
      final row = rows.where((row) => _keyAt(row) == left).firstOrNull;
      if (field >= 0 && row != null) _select(row, field);
      return .handled;
    }
    final row = _selectedRow;
    if (row == null || fields().isEmpty) return .ignored;
    final target = this.target;
    final (field, cell) = (target?.$2, target?.$3);
    final edits = field != null && _edits(field.kind);
    final picks = field != null && _picks(field.kind);
    final keys = HardwareKeyboard.instance;
    if (pressed(event, .insertRowBelow)) {
      if (event is! KeyRepeatEvent) insertBelow(_keyAt(selected!.$1)!);
      return .handled;
    }
    final column = fields().elementAtOrNull(selected!.$2);
    if (column != null &&
        (column.kind == .id || column.id == fields().title?.id) &&
        field?.kind != .checkbox &&
        pressed(event, .openRow)) {
      if (event is! KeyRepeatEvent) openRow(rowKey(row));
      return .handled;
    }
    if (pressed(event, .openRowInNewTab)) {
      if (event is! KeyRepeatEvent) openRow(rowKey(row), aside: true);
      return .handled;
    }
    if (pressed(event, .deleteRow)) {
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
      case .enter || .numpadEnter when edits || picks:
        _open();
      case .enter || .numpadEnter when field?.kind == .agent:
        if (event is! KeyRepeatEvent) openAgent(row);
      case .enter || .numpadEnter when field == null:
        if (!_explain()) return .ignored;
      case .escape:
        clear();
        leave();
      case .space when field?.kind == .checkbox:
        if (event is! KeyRepeatEvent) _toggle(row, field!, cell);
      case .backspace || .delete:
        if (field != null && cell != null && cell.kind != .empty) {
          _write(row, field, emptyValue);
        }
      default:
        final typed = event.character;
        if (typed == null ||
            !_printable(typed) ||
            keys.isControlPressed ||
            keys.isMetaPressed) {
          return .ignored;
        }
        return _opens(typed) ? .handled : .ignored;
    }
    return .handled;
  }

  bool _opens(String typed) {
    final field = target?.$2;
    if (field == null || editing || picking) return false;
    if (_edits(field.kind) || field.found && field.kind == .checkbox) {
      _startEdit(typed);
    } else if (_picks(field.kind)) {
      _startPick(typed);
    } else {
      return false;
    }
    return true;
  }

  static bool _printable(String typed) =>
      typed.isNotEmpty &&
      typed.codeUnitAt(0) >= 0x20 &&
      typed.codeUnitAt(0) != 0x7f;

  void _move(int rows, int columns) {
    final (row, field) = selected!;
    _select(
      (row + rows).clamp(0, math.max(0, rowCount() - 1)),
      (field + columns).clamp(0, math.max(0, fields().length - 1)),
    );
  }

  void _tab({required bool back}) {
    final (row, field) = selected!;
    final width = fields().length;
    var (next, at) = (row, field + (back ? -1 : 1));
    if (at >= width) (next, at) = (row + 1, 0);
    if (at < 0) (next, at) = (row - 1, width - 1);
    if (next < 0 || next >= rowCount()) return;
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
    final field = cells.picked;
    if (field == null) return widget.child;
    final date = field.kind == .date;
    if (field.kind == .file) {
      final files = cells.pickedFiles;
      return AnchoredMenu(
        height: FilesPicker.heightFor(files.length),
        onTapOutside: (_) => cells.leavePick(),
        menu: (context) => FilesPicker(
          files: cells.pickedFiles,
          onSave: (file) => unawaited(cells.save(file)),
          onRemove: cells.removeFile,
          onAdd: () => unawaited(cells.addPickedFiles()),
          onClose: cells.closePick,
          onTab: cells.tabFromPick,
          onKeys: (keys) => cells.pickKeys = keys,
        ),
        child: widget.child,
      );
    }
    if (field.kind == .link) {
      return AnchoredMenu(
        onTapOutside: (_) => cells.leavePick(),
        menu: (context) =>
            cells.linkMenu(field, cells.pickedRow!, () => cells.closePick()),
        child: TextFieldTapRegion(child: widget.child),
      );
    }
    return AnchoredMenu(
      height: date
          ? DatePicker.height
          : SelectPicker.heightFor(
              field.options.length,
              mark: field.several ? null : cells.pickedMark,
              several: field.several,
            ),
      onTapOutside: (_) => cells.leavePick(),
      menu: (context) => date
          ? DatePicker(
              text: cells.pickText,
              held: cells.target?.$3?.text,
              allowTime: true,
              locale: cells.days,
              onDay: cells.pickDay,
              onEnter: () => cells.enterDay(confirm: true),
              onClear: () => cells.pickDay(null),
              onClose: cells.closePick,
              onTab: cells.tabFromPick,
              onKeys: (keys) => cells.pickKeys = keys,
            )
          : field.several
          ? cells.valuesMenu(field, cells.pickedRow!, cells)
          : SelectPicker(
              field: field,
              mark: cells.pickedMark,
              onClear: cells.clearPick,
              text: cells.pickText,
              onPick: cells.pick,
              onCreate: cells.create,
              onClose: cells.closePick,
              onTab: cells.tabFromPick,
              onKeys: (keys) => cells.pickKeys = keys,
            ),
      child: TextFieldTapRegion(child: widget.child),
    );
  }
}
