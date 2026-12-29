import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_limits.dart';
import 'css_style.dart';
import 'css_table_border.dart';
import 'css_value.dart';

abstract interface class BoxMaker() {
  CssStyle styleOf(Json node);
  Box bare(Json node);
  Box whole(Json node);
  void fill(Box box, List<Object?> children);
  Iterable<Object?> flat(Box owner, List<Object?> children);
}

const _most = 1000;
const _wide = AppRefused('A table is too large.');
const _sections = {
  'table-row-group',
  'table-header-group',
  'table-footer-group',
};
const _columns = {'table-column', 'table-column-group'};
const _inner = {'table-caption', 'table-row', 'table-cell', ..._sections};

bool isTable(CssStyle style) =>
    style.display == 'table' || style.display == 'inline-table';

bool isTablePart(CssStyle style) =>
    !style.loose &&
    (_inner.contains(style.display) || _columns.contains(style.display));

int _count(Object? value, int most, [int least = 1]) => number(
  value is String ? num.tryParse(value) : value,
  1,
).clamp(least, most).toInt();

final class GridCell(
  final Box box,
  final TableGrid grid,
  final int row,
  var int column,
  final int across,
  final int down,
) {
  Iterable<Box> get behind sync* {
    if (grid.columns.elementAtOrNull(column) case final col?) {
      if (col.parent case final group? when !identical(group, grid.table)) {
        yield group;
      }
      yield col;
    }
    final row = box.parent!;
    yield row.parent!;
    yield row;
  }
}

final class TableGrid(final Box table) {
  var columns = <Box?>[];
  final rows = <Box>[];
  final cells = <GridCell>[];
  final slots = <(int, int), GridCell>{};
  int across = 0;
  int held = 0;

  late final bool collapsed =
      table.base.str('border-collapse', 'separate') == 'collapse';

  bool get turned => table.base.rtl;

  static int _spanOf(Box column) => _count(column.props['span'], _most);

  void seat() {
    rows.clear();
    cells.clear();
    slots.clear();
    held = 0;
    columns = [
      for (final part in _shown(table.inlines))
        if (identical(part.parent, table))
          for (final column
              in part.base.display == 'table-column'
                  ? [part]
                  : _shown(part.children))
            for (var at = _spanOf(column); at > 0; at--) column,
    ];
    if (columns.length > _most) columns.length = _most;
    for (final section in _shown(table.children)) {
      if (section.tabled?['caption'] != null) continue;
      final own = _shown(section.children).toList();
      final end = rows.length + own.length;
      for (final row in own) {
        rows.add(row);
        _seat(row, end);
      }
    }
    across = cells.fold(
      columns.length,
      (most, cell) => math.max(most, cell.column + cell.across),
    );
    if (across * rows.length > maxTablePlaces) throw _wide;
    if (turned) _turn();
    _tell();
    if (collapsed) collapse(this);
  }

  static Iterable<Box> _shown(List<Box> boxes) =>
      boxes.where((box) => !box.style.hidden);

  void _seat(Box row, int end) {
    final at = rows.length - 1;
    var column = 0;
    for (final box in _shown(row.children).toList()) {
      while (slots.containsKey((at, column))) {
        column++;
      }
      if (column >= _most) {
        row.children.length = row.children.indexOf(box);
        return;
      }
      final across = _count(box.props['colSpan'], _most - column);
      final asked = _count(box.props['rowSpan'], end - at, 0);
      final down = asked == 0 ? end - at : asked;
      held += across * down;
      if (held > maxTablePlaces) throw _wide;
      final cell = box.cell = GridCell(box, this, at, column, across, down);
      cells.add(cell);
      for (var below = 0; below < down; below++) {
        for (var right = 0; right < across; right++) {
          slots[(at + below, column + right)] ??= cell;
        }
      }
      column += across;
    }
  }

  static List<Object?> _width(Box? column) {
    if (column == null) return const [null, null];
    final own = column.base.map['width'];
    final width = own ?? column.parent!.base.map['width'];
    final given = identical(column.parent, column.parent?.grid?.table)
        ? own
        : width;
    return switch (given) {
      final num px => [px, null],
      [num(), final num share] => [null, share / 100],
      _ => const [null, null],
    };
  }

  void _tell() {
    final style = table.base;
    final gap = style.list('border-spacing');
    for (final cell in cells) {
      final align = switch (cell.box.base.map['vertical-align']) {
        {'middle': _} => 'middle',
        final Object set when set == 'top' || set == 'bottom' => set,
        _ => 'baseline',
      };
      cell.box.tabled = {
        'cell': [cell.column, cell.across, cell.down, align],
      };
    }
    table.tabled = {
      'table': {
        'fixed': style.str('table-layout') == 'fixed',
        'gap': collapsed || gap.length != 2 ? const [0, 0] : gap,
        'columns': [for (final column in columns) _width(column)],
      },
    };
  }

  void _turn() {
    columns = [
      for (var at = across - 1; at >= 0; at--) columns.elementAtOrNull(at),
    ];
    for (final cell in cells) {
      cell.column = across - cell.column - cell.across;
    }
    final held = {...slots};
    slots.clear();
    for (final MapEntry(key: (row, column), :value) in held.entries) {
      slots[(row, across - 1 - column)] = value;
    }
  }

  double get gap => number(table.base.list('border-spacing').firstOrNull, 0);

  double left(int column) =>
      _edge(column, (cell, place) => cell.column == column ? place.left : null);

  double top(int row) {
    if (row < rows.length) return _within(rows[row]).top;
    return rows.isEmpty ? 0 : _within(rows.last).bottom;
  }

  Rect _within(Box box) => (box.global - table.global) & box.size;

  double _edge(int column, double? Function(GridCell cell, Rect place) read) {
    for (final cell in cells) {
      if (read(cell, _within(cell.box)) case final edge?) return edge;
    }
    final whole = rows.isEmpty ? table.contentRect : _within(rows.first);
    if (column <= 0) return whole.left;
    if (column >= across) return whole.right;
    for (final cell in cells) {
      if (cell.column + cell.across != column) continue;
      return _within(cell.box).right + (collapsed ? 0 : gap);
    }
    final before = left(column - 1);
    return before + (whole.right - before) / (across - column + 1);
  }

  void place() {
    if (rows.isEmpty) return;
    final (above, below) = (top(0), top(rows.length));
    void put(Box box, int from, int to) => box
      ..anchor = table
      ..pos = Offset(left(from), above)
      ..size = Size(_right(to) - left(from), below - above);
    for (final (index, column) in columns.indexed) {
      if (column == null) continue;
      final first = columns.indexOf(column);
      final last = columns.lastIndexOf(column);
      if (first == index) put(column, first, last);
      final group = column.parent!;
      if (identical(group, table) || group.children.firstOrNull != column) {
        continue;
      }
      bool within(Box? other) =>
          other != null && identical(other.parent, group);
      put(group, columns.indexWhere(within), columns.lastIndexWhere(within));
      for (final inner in group.children) {
        inner.anchor = table;
      }
    }
  }

  double _right(int column) => _edge(
    column + 1,
    (cell, place) =>
        cell.column + cell.across == column + 1 ? place.right : null,
  );
}

final class TableMaker(final BoxMaker maker) {
  Box anonymous(Box parent, List<Object?> children) {
    final table = _plain(parent.base, 'table');
    make(table, children);
    return table;
  }

  static Box _plain(CssStyle from, String display, [Json props = const {}]) =>
      Box(
        '#$display',
        props,
        CssStyle({...from.inherited, 'display': display}),
      );

  static void _adopt(Box parent, Box child) {
    child.parent = parent;
    parent.children.add(child);
  }

  String _kind(Object? child) {
    if (child is! Json) return '';
    final style = maker.styleOf(child);
    return style.loose ? '' : style.display;
  }

  void make(Box table, List<Object?> children) {
    final grid = table.grid = TableGrid(table);
    final (captions, columns) = (<Json>[], <Json>[]);
    final rest = <Object?>[];
    Json? head, foot;
    for (final child in maker.flat(table, children)) {
      switch (_kind(child)) {
        case 'table-caption':
          captions.add(child! as Json);
        case final kind when _columns.contains(kind):
          columns.add(child! as Json);
        case 'table-header-group' when head == null:
          head = child! as Json;
        case 'table-footer-group' when foot == null:
          foot = child! as Json;
        default:
          rest.add(child);
      }
    }
    for (final caption in captions) {
      final box = maker.whole(caption);
      box.tabled = {'caption': box.base.str('caption-side', 'top')};
      _adopt(table, box);
    }
    _columned(table, columns);
    if (head != null) _section(grid, head);
    for (final run in _runs(rest, _sections.contains)) {
      switch (run) {
        case [final Json section] when _sections.contains(_kind(section)):
          _section(grid, section, body: true);
        default:
          final section = _plain(table.base, 'table-row-group')
            ..tabled = const {'section': true};
          _adopt(table, section);
          _filled(grid, section, run);
      }
    }
    if (foot != null) _section(grid, foot);
    grid.seat();
  }

  Iterable<List<Object?>> _runs(
    List<Object?> children,
    bool Function(String kind) whole,
  ) sync* {
    var run = <Object?>[];
    bool blank(Object? child) => child is! Json && '$child'.trim().isEmpty;
    for (final child in children) {
      if (!whole(_kind(child))) {
        if (run.isNotEmpty || !blank(child)) run.add(child);
        continue;
      }
      if (run.any((child) => !blank(child))) yield run;
      run = [];
      yield [child];
    }
    if (run.any((child) => !blank(child))) yield run;
  }

  void _section(TableGrid grid, Json node, {bool body = false}) {
    final section = maker.bare(node)..tabled = {'section': body};
    _adopt(grid.table, section);
    _filled(
      grid,
      section,
      maker.flat(section, (node['children'] as List?) ?? const []).toList(),
    );
  }

  void _filled(TableGrid grid, Box section, List<Object?> children) {
    for (final run in _runs(children, (kind) => kind == 'table-row')) {
      final Box row;
      final List<Object?> inside;
      if (run case [final Json node] when _kind(node) == 'table-row') {
        row = maker.bare(node);
        inside = maker
            .flat(row, (node['children'] as List?) ?? const [])
            .toList();
      } else {
        row = _plain(section.base, 'table-row');
        inside = run;
      }
      row.tabled = const {'row': true};
      _adopt(section, row);
      _celled(row, inside);
    }
  }

  void _celled(Box row, List<Object?> children) {
    for (final run in _runs(children, (kind) => kind == 'table-cell')) {
      if (run case [final Json node] when _kind(node) == 'table-cell') {
        _adopt(row, maker.whole(node));
      } else {
        final box = _plain(row.base, 'table-cell');
        maker.fill(box, run);
        _adopt(row, box);
      }
    }
  }

  void _columned(Box table, List<Json> nodes) {
    for (final node in nodes) {
      final box = maker.bare(node)..parent = table;
      table.inlines = [...table.inlines, box];
      if (_kind(node) == 'table-column') continue;
      for (final child in maker.flat(
        box,
        (node['children'] as List?) ?? const [],
      )) {
        if (_kind(child) != 'table-column') continue;
        final column = maker.bare(child! as Json);
        _adopt(box, column);
        table.inlines = [...table.inlines, column];
      }
      if (box.children.isNotEmpty) continue;
      _adopt(box, _plain(box.base, 'table-column', box.props));
    }
  }
}
