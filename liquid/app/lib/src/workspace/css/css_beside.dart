import 'dart:math' as math;

import 'package:flutter/painting.dart';

typedef Band = ({double y, double left, double right});
typedef Floated = ({double y, double width, double height, bool right});

final class Beside {
  Beside(this.width, List<Band> given)
    : _bands = given.isEmpty ? [(y: 0, left: 0, right: width)] : [...given],
      floats = [];

  Beside.of(Beside other)
    : width = other.width,
      _bands = other._bands,
      _least = other._least,
      floats = [...other.floats];

  final double width;
  List<Band> _bands;
  double _least = 0;
  final List<Floated> floats;

  Iterable<Band> _over(double top, double bottom) sync* {
    for (final (index, band) in _bands.indexed) {
      final end = index + 1 < _bands.length
          ? _bands[index + 1].y
          : double.infinity;
      final starts = index == 0 || band.y <= top;
      if ((starts || band.y < bottom) && end > top) yield band;
    }
  }

  (double, double) room(double top, double height) {
    var (left, right) = (0.0, width);
    for (final band in _over(top, top + height)) {
      left = math.max(left, band.left);
      right = math.min(right, band.right);
    }
    return (left, math.max(left, right));
  }

  bool narrow(double top, double height) => room(top, height) != (0.0, width);

  bool plain(double top) {
    final ahead = _over(top, .infinity).toList();
    return ahead.length < 3 &&
        (ahead.last.left, ahead.last.right) == (0.0, width);
  }

  double? below(double top) =>
      _bands.map((band) => band.y).where((y) => y > top).firstOrNull;

  double cleared(double top, String clear) {
    var at = top;
    for (final (index, band) in _bands.indexed) {
      if (index + 1 == _bands.length) break;
      final held =
          band.left > 0 && clear != 'right' ||
          band.right < width && clear != 'left';
      if (held) at = math.max(at, _bands[index + 1].y);
    }
    for (final (:y, width: _, :height, :right) in floats) {
      if (clear != (right ? 'left' : 'right')) at = math.max(at, y + height);
    }
    return at;
  }

  double place(Size size, double top, {required bool right, String? clear}) {
    var y = math.max(top, _least);
    if (clear != null) y = cleared(y, clear);
    while (true) {
      final (from, to) = room(y, size.height);
      final next = below(y);
      if (size.width <= to - from + 0.01 || next == null) {
        final x = right ? math.max(from, to - size.width) : from;
        _hold(y, size, x, right: right);
        return x;
      }
      y = next;
    }
  }

  double get last => floats.last.y;

  void _hold(double y, Size size, double x, {required bool right}) {
    _least = y;
    floats.add((y: y, width: size.width, height: size.height, right: right));
    if (size.height <= 0 || size.width <= 0) return;
    final bottom = y + size.height;
    final made = <Band>[];
    for (final (index, band) in _bands.indexed) {
      final end = index + 1 < _bands.length
          ? _bands[index + 1].y
          : double.infinity;
      final start = index == 0 ? math.min(band.y, y) : band.y;
      final (from, to) = (math.max(start, y), math.min(end, bottom));
      if (from >= to) {
        made.add(band);
        continue;
      }
      if (start < from) {
        made.add((y: start, left: band.left, right: band.right));
      }
      made.add((
        y: from,
        left: right ? band.left : math.max(band.left, x + size.width),
        right: right ? math.min(band.right, x) : band.right,
      ));
      if (to < end) made.add((y: to, left: band.left, right: band.right));
    }
    _bands = made;
  }
}
