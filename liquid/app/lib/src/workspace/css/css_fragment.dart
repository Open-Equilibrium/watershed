import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_kinds.dart';
import 'css_layout.dart';
import 'css_limits.dart';
import 'css_lines.dart';

const _slack = 0.01;
const _step = 1 / 64;
const _tries = 200;

Fragments balanced(Box strip, double natural, int count, double? most) {
  double held(double height) =>
      most != null && most > 0 ? math.min(most, height) : height;
  final even = _even(Fragments.runs(strip, natural), count);
  var height = held(math.max(even, Fragments.least(strip)));
  for (var turn = 0; ; turn++) {
    final cut = Fragments.of(strip, height);
    final fits =
        height <= 0 || !cut._torn && cut.end <= count * height + _slack;
    if (fits || turn == _tries || height == most || !cut._short.isFinite) {
      return cut;
    }
    height = held(height + math.max(_step, cut._short));
  }
}

Box? unsplit(Box strip, Box box, double height) {
  Box? held;
  for (Box? up = box; up != null && !identical(up, strip); up = up.parent) {
    if (!up.isText &&
        Fragments._whole(up) &&
        up.size.height <= height + _slack) {
      held = up;
    }
  }
  return held;
}

double _even(List<double> runs, int count) {
  final cuts = List.filled(runs.length, 1);
  double each(int run) => runs[run] / cuts[run];
  int longest() =>
      Iterable<int>.generate(runs.length)
          .reduce((one, other) => each(other) > each(one) ? other : one);
  for (var made = runs.length; made < count; made++) {
    cuts[longest()]++;
  }
  return each(longest());
}

final class Fragments._(final Box strip, final double height) {
  factory Fragments.of(Box strip, double height) {
    final cut = Fragments._(strip, height);
    if (height > 0) cut._walk(strip, 0);
    cut.end = height > 0
        ? _floating(strip).fold(cut._ended, math.max)
        : strip.size.height;
    return cut;
  }

  late final double end;
  double _short = .infinity;
  double _ended = 0;
  bool _torn = false;
  final _moved = <Box, double>{};
  final _grown = <Box, double>{};
  final _rows = <Box, List<double>>{};

  static Iterable<double> _floating(Box strip) => [
    for (final box in strip.children)
      if (box.style.floats) box.pos.dy + box.size.height,
  ];

  static List<double> runs(Box strip, double natural) {
    final cuts = [0.0];
    void visit(Box box, double top) {
      Box? before;
      for (final child in _kids(box)) {
        final at = top + child.pos.dy;
        if (before != null && _parts(before, child)) cuts.add(at);
        if (!child.isText && !_whole(child)) visit(child, at);
        before = child;
      }
    }

    visit(strip, 0);
    cuts.add(natural);
    return [
      for (var index = 1; index < cuts.length; index++)
        math.max(0, cuts[index] - cuts[index - 1]),
    ];
  }

  static bool _parts(Box before, Box after) =>
      _forces(before, 'break-after', (kids) => kids.last) ||
      _forces(after, 'break-before', (kids) => kids.first);

  static double least(Box around) =>
      around.children.where((box) => !box.hidden).fold(0, (most, box) {
        final own = box.isText
            ? (box.lines?.rows ?? const []).fold(
                0.0,
                (most, row) => math.max(most, row.bottom - row.top),
              )
            : _whole(box)
            ? box.size.height
            : 0.0;
        final inner = math.max(most, least(box));
        return box.node >= 0 ? math.max(inner, own) : inner;
      });

  static const _open = {'visible', 'clip'};

  static bool _whole(Box box) {
    final display = box.style.display;
    return box.replaced ||
        box.isField ||
        box.grid != null ||
        box.base.map['line-clamp'] != null ||
        const [
          'overflow-x',
          'overflow-y',
        ].any((side) => !_open.contains(box.style.str(side, 'visible'))) ||
        box.children.isNotEmpty &&
            (display.endsWith('flex') || display.endsWith('grid')) ||
        _avoids(box, 'break-inside');
  }

  static bool _avoids(Box box, String name) =>
      const {'avoid', 'avoid-column'}.contains(box.style.str(name));

  static bool _forces(Box box, String name, Box Function(List<Box>) edge) {
    if (box.isText) return false;
    if (box.style.str(name) == 'column') {
      return true;
    }
    final kids = _whole(box) ? const <Box>[] : _kids(box);
    return kids.isNotEmpty && _forces(edge(kids), name, edge);
  }

  static List<Box> _kids(Box box) => [
    for (final child in box.children)
      if (!child.shape &&
          !child.style.hidden &&
          !child.style.loose &&
          !child.style.floats)
        child,
  ];

  double _below(double y) => (((y + _slack) / height).floor() + 1) * height;

  bool _starts(double y) => y - (_below(y) - height) < _slack;

  static int _count(Box box, String name) =>
      box.parent!.style.n(name, 2).toInt();

  static double _leadOf(Box box, double height, double room) {
    if (box.isText) {
      final rows = box.lines?.rows ?? const [];
      if (rows.isEmpty) return 0;
      return rows[math.min(_count(box, 'orphans'), rows.length) - 1].bottom;
    }
    if (_whole(box)) return box.size.height;
    final kids = _kids(box);
    return kids.isEmpty ? 0 : _led(kids, height, room);
  }

  static double _led(List<Box> kids, double height, double room) {
    final down = kids.first.pos.dy;
    return down + _lead(kids, 0, height, room - down);
  }

  static double _lead(List<Box> kids, int index, double height, double room) {
    final box = kids[index];
    final own = _leadOf(box, height, room);
    final torn =
        !_whole(box) && own <= room + _slack && box.size.height > room + _slack;
    if (torn || index + 1 == kids.length) return own;
    final next = kids[index + 1];
    if (!_avoids(box, 'break-after') && !_avoids(next, 'break-before')) {
      return own;
    }
    final down = next.pos.dy - box.pos.dy;
    return down + _lead(kids, index + 1, height, room - down);
  }

  double _walk(Box box, double top) {
    var extra = 0.0;
    Box? before;
    var ended = top;
    final kids = _kids(box);
    for (final (index, child) in kids.indexed) {
      var at = top + child.pos.dy + extra;
      final edge = ((ended - _slack) / height).ceil() * height;
      if (before != null && edge <= at && edge > top) {
        extra += edge - at;
        at = edge;
      }
      final limit = _below(at);
      final forced = before != null && _parts(before, child);
      final over = at + _lead(kids, index, height, limit - at) - limit;
      if (!forced && over > _slack) _short = math.min(_short, over);
      _torn |= _starts(at) && over > _slack;
      if (!_starts(at) && (forced || over > _slack)) {
        extra += limit - at;
        at = limit;
      }
      _moved[child] = extra;
      final grown = child.isText
          ? _lines(child, at)
          : _whole(child) && child.size.height <= height + _slack
          ? 0.0
          : _walk(child, at);
      final fixed = child.style.map['height'] is num;
      if (grown != 0 && !fixed) _grown[child] = grown;
      if (!fixed) extra += grown;
      final inside = _ended;
      ended = at + child.size.height + (fixed ? 0 : grown);
      final past = ended - math.max(_below(ended) - height, _below(at));
      if (!child.isText && past > _slack && inside <= ended - past + _slack) {
        _short = math.min(_short, past);
      }
      _ended = ended;
      before = child;
    }
    return extra;
  }

  double _lines(Box box, double top) {
    final rows = box.lines?.rows ?? const [];
    final (first, last) = (_count(box, 'orphans'), _count(box, 'widows'));
    final by = List.filled(rows.length, 0.0);
    var (extra, from) = (0.0, 0);
    for (var index = 0; index < rows.length; index++) {
      final row = rows[index];
      final at = top + row.top + extra;
      final limit = _below(top + rows[from].top + by[from]);
      final over = at + row.bottom - row.top - limit;
      if (over > _slack) {
        final kept = math.min(index, rows.length - last);
        final cut = math.max(from + first, kept);
        _short = math.min(_short, over);
        _torn |= index < from + first;
        if (index >= from + first) {
          extra += limit - (top + rows[cut].top + extra);
          for (var moved = cut; moved < index; moved++) {
            by[moved] = extra;
          }
          from = cut;
        }
      }
      by[index] = extra;
    }
    if (extra != 0) _rows[box] = by;
    return extra;
  }

  void _refuseClones() {
    void visit(Box box, double top) {
      for (final child in _kids(box)) {
        if (child.isText || _whole(child)) continue;
        final at = top + child.pos.dy;
        if (child.clones && at + child.size.height > _below(at) + _slack) {
          throw const AppRefused(
            'box-decoration-break: clone does not reach over columns; '
            'use break-inside: avoid.',
          );
        }
        visit(child, at);
      }
    }

    visit(strip, 0);
  }

  void commit(LayoutHost host) {
    for (final MapEntry(key: box, value: by) in _moved.entries) {
      box.pos += Offset(0, by);
    }
    for (final MapEntry(key: box, value: by) in _grown.entries) {
      box.size += Offset(0, by);
    }
    _refuseClones();
    strip.size = Size(strip.size.width, end);
    for (final MapEntry(key: box, value: by) in _rows.entries) {
      _shift(box.lines!, by);
      host.stage(box);
      box.flow = null;
    }
  }
}

void _shift(InlineLines lines, List<double> by) {
  final rows = lines.rows;
  var row = 0;
  for (final (index, part) in lines.parts.indexed) {
    if (index < lines.flowing) {
      while (row + 1 < rows.length && rows[row + 1].part <= index) {
        row++;
      }
      part.lower(by[row]);
    } else {
      final beside = rows.lastIndexWhere((row) => row.top <= part.rect.top);
      part.lower(by[math.max(0, beside)]);
    }
  }
  for (final part in lines.gone) {
    final row = rows.lastIndexWhere((row) => row.top <= part.rect.center.dy);
    part.lower(by[math.max(0, row)]);
  }
}
