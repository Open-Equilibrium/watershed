import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../rust/api/database.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import 'table_data.dart';
import 'table_selection.dart';

typedef CellPlace = (int row, int field);

@immutable
class const CellRange(
  final int top,
  final int left,
  final int bottom,
  final int right,
) {
  factory CellRange.between(CellPlace a, CellPlace b) => CellRange(
    math.min(a.$1, b.$1),
    math.min(a.$2, b.$2),
    math.max(a.$1, b.$1),
    math.max(a.$2, b.$2),
  );

  int get height => bottom - top + 1;
  int get width => right - left + 1;
  bool get single => height == 1 && width == 1;

  bool meets(int row) => row >= top && row <= bottom;

  bool holds(int row, int field) =>
      meets(row) && field >= left && field <= right;

  @override
  bool operator ==(Object other) =>
      other is CellRange &&
      other.top == top &&
      other.left == left &&
      other.bottom == bottom &&
      other.right == right;

  @override
  int get hashCode => Object.hash(top, left, bottom, right);
}

class RangeSelection({
  required final CellSelection cells,
  required final Future<BridgeRow?> Function(int row) load,
}) extends ChangeNotifier {
  this {
    cells.onPlaced = drop;
  }

  CellPlace? _corner;
  String? _cornerRow;
  String? _cornerField;
  int _down = 0;

  bool _wide = false;
  bool _tall = false;

  int _asked = 0;

  bool get several => switch (range) {
    final range? => !range.single,
    null => false,
  };

  bool get rows => _wide;

  int get _lastRow => cells.rowCount() - 1;
  int get _lastField => cells.fields().length - 1;

  CellRange? get range {
    final at = cells.selected;
    if (at == null || _lastRow < 0 || _lastField < 0) return null;
    final held = CellRange.between(at, _corner ?? at);
    return CellRange(
      _tall ? 0 : held.top,
      _wide ? 0 : held.left,
      _tall ? _lastRow : held.bottom,
      _wide ? _lastField : held.right,
    );
  }

  void drop() {
    _asked++;
    if (_corner == null && !_wide && !_tall) return;
    _corner = null;
    _wide = _tall = false;
    notifyListeners();
  }

  void to(int row, int field, {bool reveal = true}) {
    final at = cells.selected;
    if (at == null || _lastRow < 0 || _lastField < 0) return;
    _asked++;
    final corner = (row.clamp(0, _lastRow), field.clamp(0, _lastField));
    final same = corner == (_corner ?? at);
    _corner = corner;
    _cornerRow = _keyOf(corner.$1);
    _cornerField = cells.fields()[corner.$2].id;
    _down = corner.$1 - at.$1;
    if (reveal) cells.reveal(corner.$1, _wide ? at.$2 : corner.$2);
    if (!same) notifyListeners();
  }

  void select(CellRange range) {
    cells.put(range.top, range.left);
    to(range.bottom, range.right, reveal: false);
  }

  void rowsTo(int row) {
    if (cells.selected == null) cells.select(row, 0);
    _wide = true;
    _tall = false;
    to(row, cells.selected?.$2 ?? 0, reveal: false);
    notifyListeners();
  }

  void column(int field) {
    if (_lastRow < 0) return;
    cells.select(0, field);
    _tall = true;
    notifyListeners();
  }

  void _whole({bool wide = false, bool tall = false}) {
    if (cells.selected == null) return;
    _wide = _wide || wide;
    _tall = _tall || tall;
    notifyListeners();
  }

  String? _keyOf(int row) => switch (cells.rowAt(row)) {
    final shown? => cells.keyAt?.call(row) ?? rowKey(shown),
    null => null,
  };

  void relocate(int? Function(String row) indexOf) {
    final corner = _corner;
    if (corner == null) return;
    final at = cells.selected;
    if (at == null) return drop();
    final key = _cornerRow ??= _keyOf(corner.$1);
    final unread = corner.$1 <= _lastRow && _keyOf(corner.$1) == null;
    final row =
        (key == null ? null : indexOf(key)) ?? (unread ? corner.$1 : null);
    final field = cells.fields().indexWhere((it) => it.id == _cornerField);
    if (field < 0 || row == null || !_tall && row - at.$1 != _down) {
      return drop();
    }
    if ((row, field) == corner) return;
    _corner = (row, field);
    notifyListeners();
  }

  KeyEventResult key(KeyEvent event) {
    if (cells.selected == null) return .ignored;
    final keys = HardwareKeyboard.instance;
    final (shift, meta) = (keys.isShiftPressed, keys.isLeadPressed);
    if (keys.isAltPressed) return .ignored;
    if (event.logicalKey == .space &&
        keys.isControlPressed &&
        !keys.isMetaPressed &&
        !shift) {
      _whole(tall: true);
      return .handled;
    }
    if (keys.isOtherLeadPressed) return .ignored;
    switch (event.logicalKey) {
      case .arrowUp when shift:
        _step(-1, 0, far: meta);
      case .arrowDown when shift:
        _step(1, 0, far: meta);
      case .arrowLeft when shift:
        _step(0, -1, far: meta);
      case .arrowRight when shift:
        _step(0, 1, far: meta);
      case .space when shift && !meta:
        _whole(wide: true);
      case .keyA when meta && !shift:
        _whole(wide: true, tall: true);
      case .escape when several:
        drop();
      default:
        return .ignored;
    }
    return .handled;
  }

  void _step(int down, int across, {required bool far}) {
    if (_wide && across != 0 || _tall && down != 0) return;
    final corner = _corner ?? cells.selected!;
    if (!far) return to(corner.$1 + down, corner.$2 + across);
    unawaited(_far(corner, down, across));
  }

  Future<void> _far(CellPlace from, int down, int across) async {
    final asked = ++_asked;
    var (row, field) = from;
    bool more() =>
        row + down >= 0 &&
        row + down <= _lastRow &&
        field + across >= 0 &&
        field + across <= _lastField;
    Future<bool> filled(int row, int field) async =>
        switch (cells.rowAt(row) ?? await load(row)) {
          final shown? => _filled(shown, cells.fields()[field]),
          null => false,
        };
    if (!more()) return;
    final within =
        await filled(row, field) && await filled(row + down, field + across);
    while (asked == _asked && more()) {
      final next = await filled(row + down, field + across);
      if (within && !next) break;
      (row, field) = (row + down, field + across);
      if (!within && next) break;
    }
    if (asked == _asked) to(row, field);
  }

  bool _filled(BridgeRow row, BridgeField column) {
    final native = cells.fieldIn(row, column);
    final cell = native == null ? null : cellOf(row, native.id);
    return switch (cell?.kind) {
      null || .empty => false,
      .checkbox => cell!.checked,
      .text => cell!.text?.isNotEmpty ?? false,
      _ => true,
    };
  }

  Decoration? mark(BuildContext context, int row, int field) {
    final held = several ? range : null;
    if (held == null || !held.holds(row, field)) {
      return cells.mark(context, row, field);
    }
    if ((row, field) == cells.selected) return cells.mark(context, row, field);
    final accent = context.ws.accent;
    final line = BorderSide(color: accent.withValues(alpha: 0.45));
    return BoxDecoration(
      color: accent.withValues(alpha: 0.1),
      border: Border(
        top: row == held.top ? line : .none,
        bottom: row == held.bottom ? line : .none,
        left: field == held.left ? line : .none,
        right: field == held.right ? line : .none,
      ),
    );
  }
}
