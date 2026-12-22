import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_edge.dart';
import 'css_ink.dart';
import 'css_line.dart';
import 'css_style.dart';
import 'css_table.dart';
import 'css_value.dart';

typedef _Edge = ({double width, String line, Color colour});

const _ranks = [
  'inset',
  'groove',
  'outset',
  'ridge',
  'dotted',
  'dashed',
  'solid',
  'double',
];

bool _beats(_Edge? one, _Edge? other) {
  if (one == null) return false;
  if (other == null || one.width != other.width) {
    return other == null || one.width > other.width;
  }
  return _ranks.indexOf(one.line) > _ranks.indexOf(other.line);
}

Box? _at(List<Box?> all, int index) =>
    index < 0 ? null : all.elementAtOrNull(index);

final class _Winner {
  _Edge? edge;
  bool hidden = false;

  void offer(Box? box, int side, CssStyle Function(Box box) styleOf) {
    if (box == null || hidden) return;
    final style = styleOf(box);
    final line = style.borderStyles[side];
    if (line == 'hidden') {
      hidden = true;
      edge = null;
      return;
    }
    final width = style.borderWidths[side];
    if (line == 'none' || width <= 0) return;
    final mine = (width: width, line: line, colour: style.borderColours[side]);
    if (_beats(mine, edge)) edge = mine;
  }
}

final class _Edges {
  _Edges(this.grid, this.styleOf);

  final TableGrid grid;
  final CssStyle Function(Box box) styleOf;
  final _known = <(bool, int, int), _Edge?>{};

  int get _down => grid.rows.length;

  Box? _group(int column) {
    final group = _at(grid.columns, column)?.parent;
    return identical(group, grid.table) ? null : group;
  }

  _Edge? upright(int row, int line) {
    if (row < 0 || row >= _down || line < 0 || line > grid.across) return null;
    return _known.putIfAbsent((true, row, line), () {
      final before = grid.slots[(row, line - 1)];
      final after = grid.slots[(row, line)];
      if (before != null && identical(before, after)) return null;
      final won = _Winner();
      void offer(Box? box, int side) => won.offer(box, side, styleOf);
      void pair(Box? left, Box? right) {
        if (!grid.turned) offer(left, 2);
        offer(right, 0);
        if (grid.turned) offer(left, 2);
      }

      pair(before?.box, after?.box);
      final outer = line == 0 || line == grid.across;
      final side = line == 0 ? 0 : 2;
      if (outer) {
        offer(grid.rows[row], side);
        offer(grid.rows[row].parent, side);
      }
      pair(_at(grid.columns, line - 1), _at(grid.columns, line));
      final (left, right) = (_group(line - 1), _group(line));
      if (!identical(left, right)) pair(left, right);
      if (outer) offer(grid.table, side);
      return won.edge;
    });
  }

  _Edge? level(int line, int column) {
    if (line < 0 || line > _down || column < 0 || column >= grid.across) {
      return null;
    }
    return _known.putIfAbsent((false, line, column), () {
      final above = grid.slots[(line - 1, column)];
      final below = grid.slots[(line, column)];
      if (above != null && identical(above, below)) return null;
      final won = _Winner();
      void offer(Box? box, int side) => won.offer(box, side, styleOf);
      offer(above?.box, 3);
      offer(below?.box, 1);
      final before = _at(grid.rows, line - 1);
      final after = _at(grid.rows, line);
      final (upper, lower) = (line > 0 ? before : null, after);
      offer(upper, 3);
      offer(lower, 1);
      if (!identical(upper?.parent, lower?.parent)) {
        offer(upper?.parent, 3);
        offer(lower?.parent, 1);
      }
      if (line == 0 || line == _down) {
        final side = line == 0 ? 1 : 3;
        offer(_at(grid.columns, column), side);
        offer(_group(column), side);
        offer(grid.table, side);
      }
      return won.edge;
    });
  }
}

void collapse(TableGrid grid) {
  final edges = _Edges(grid, (box) => box.base);
  double most(Iterable<_Edge?> all) =>
      all.fold(0.0, (most, edge) => math.max(most, edge?.width ?? 0)) / 2;
  Json sides(int left, int top, int right, int bottom) => {
    'border-left-width': most([
      for (var row = top; row < bottom; row++) edges.upright(row, left),
    ]),
    'border-right-width': most([
      for (var row = top; row < bottom; row++) edges.upright(row, right),
    ]),
    'border-top-width': most([
      for (var column = left; column < right; column++)
        edges.level(top, column),
    ]),
    'border-bottom-width': most([
      for (var column = left; column < right; column++)
        edges.level(bottom, column),
    ]),
  };
  for (final cell in grid.cells) {
    cell.box.tabled = {
      ...cell.box.tabled!,
      ...sides(
        cell.column,
        cell.row,
        cell.column + cell.across,
        cell.row + cell.down,
      ),
    };
  }
  grid.table.tabled = {
    ...grid.table.tabled!,
    for (final side in const ['left', 'top', 'right', 'bottom'])
      'padding-$side': 0,
    if (grid.rows.isNotEmpty) ...sides(0, 0, grid.across, grid.rows.length),
  };
}

void paintGrid(Canvas canvas, AppInk ink, Offset at, TableGrid grid) =>
    _GridPainter(canvas, ink, at, grid).paint();

final class _GridPainter {
  _GridPainter(this.canvas, this.ink, this.at, this.grid);

  final Canvas canvas;
  final AppInk ink;
  final Offset at;
  final TableGrid grid;
  late final _edges = _Edges(grid, (box) => box.style);
  late final _across = [
    for (var line = 0; line <= grid.across; line++) grid.left(line),
  ];
  late final _down = [
    for (var line = 0; line <= grid.rows.length; line++) grid.top(line),
  ];

  double _even(double at, double away) => (at + away).roundToDouble() - away;

  double _start(bool level, int line, double width) {
    final place = grid.table.global;
    return level
        ? _even(_across[line] - width / 2, place.dx)
        : _even(_down[line] - width / 2, place.dy);
  }

  void paint() {
    for (var line = 0; line < _down.length; line++) {
      _row(line, grid.across, level: true);
    }
    for (var line = 0; line < _across.length; line++) {
      _row(line, grid.rows.length, level: false);
    }
  }

  _Edge? _edge(int line, int place, bool level) =>
      level ? _edges.level(line, place) : _edges.upright(place, line);

  ({double width, bool covers}) _joint(
    _Edge edge,
    int line,
    int place,
    _Edge? next,
    bool level,
  ) {
    final crossing = [
      _edge(place, line - 1, !level),
      _edge(place, line, !level),
    ];
    final width = crossing.fold(
      0.0,
      (most, edge) => math.max(most, edge?.width ?? 0),
    );
    final beaten = crossing.any(
      (other) =>
          _beats(other, edge) ||
          !level && other != null && !_beats(edge, other),
    );
    return (width: width, covers: !beaten && !_beats(next, edge));
  }

  void _row(int line, int many, {required bool level}) {
    for (var place = 0; place < many; place++) {
      final edge = _edge(line, place, level);
      if (edge == null) continue;
      final before = _edge(line, place - 1, level);
      final first = _joint(edge, line, place, before, level);
      final led = before != null && before != edge && !_beats(edge, before);
      var from = _start(level, place, first.width);
      if (!first.covers || led) from += first.width;
      while (true) {
        final next = _edge(line, place + 1, level);
        final last = _joint(edge, line, place + 1, next, level);
        if (next == edge && last.covers) {
          place++;
          continue;
        }
        var to = _start(level, place + 1, last.width);
        if (last.covers) to += last.width;
        if (to > from) _draw(edge, line, from, to, level);
        break;
      }
    }
  }

  void _draw(_Edge edge, int line, double from, double to, bool level) {
    final (:width, line: kind, :colour) = edge;
    final start = _start(!level, line, width);
    Rect part(double after, double thick) => level
        ? Rect.fromLTWH(from, start + after, to - from, thick).shift(at)
        : Rect.fromLTWH(start + after, from, thick, to - from).shift(at);
    void fill(Rect rect, Color colour) => canvas.drawRect(
      rect,
      Paint()
        ..color = colour
        ..isAntiAlias = false,
    );
    final side = level ? 1 : 0;
    switch (kind) {
      case 'dotted' || 'dashed':
        final whole = part(0, width);
        strokeLine(
          canvas,
          ink,
          level ? whole.centerLeft : whole.topCenter,
          level ? whole.centerRight : whole.bottomCenter,
          colour,
          width,
          kind,
        );
      case 'double' when width >= 3:
        final third = ((width + 1) / 3).floorToDouble();
        fill(part(0, third), colour);
        fill(part(width - third, third), colour);
      case 'groove' || 'ridge' || 'inset' || 'outset':
        final dug = kind == 'groove' || kind == 'outset';
        final half = (width / 2).ceilToDouble();
        fill(part(0, half), sunken(colour, side, inwards: dug));
        fill(part(half, width - half), sunken(colour, side, inwards: !dug));
      default:
        fill(part(0, width), colour);
    }
  }
}

void paintBehind(GridCell cell, void Function(Box box, Rect rect) paint) {
  final away = cell.box.global;
  for (final box in cell.behind) {
    if (box.style.visible) paint(box, (box.global - away) & box.size);
  }
}
