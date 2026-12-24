import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui';

const offColour = 2;
const offSmooth = 3;
const offEdge = 0.35;
const offSpread = 0.08;
const offInk = 0.06;
const offPlace = 0.3;
const fewest = 6;

const _rounded = 2;
const _plain = 1;
const _steady = 6;
const _rough = 6;
const _run = 15;
const _cell = 16;
const _small = 160000;

typedef Spot = ({String kind, Rect where, double by, int size});

final class Bitmap(final int width, final int height, final Uint8List bytes) {
  Bitmap halved() {
    final (w, h) = (width ~/ 2, height ~/ 2);
    final made = Uint8List(w * h * 4);
    final row = width * 4;
    for (var y = 0; y < h; y++) {
      for (var at = 0; at < w * 4; at++) {
        final from = 2 * y * row + (at >> 2) * 8 + (at & 3);
        final sum =
            bytes[from] +
            bytes[from + 4] +
            bytes[from + row] +
            bytes[from + row + 4];
        made[(y * w) * 4 + at] = (sum + 2) >> 2;
      }
    }
    return Bitmap(w, h, made);
  }
}

Rect? uncompared(List<Bitmap> want, List<Bitmap> got) {
  if (want.isEmpty || got.isEmpty) throw StateError('A picture is missing');
  int high(List<Bitmap> strips) =>
      strips.fold(0, (sum, strip) => sum + strip.height);
  final (a, b) = (high(want), high(got));
  final (left, right) = (want.first.width, got.first.width);
  final (wide, tall) = (math.max(left, right), math.max(a, b));
  if ((a - b).abs() > _rounded) {
    return .fromLTRB(0, math.min(a, b) + 0.0, wide + 0.0, tall + 0.0);
  }
  if ((left - right).abs() > _rounded) {
    return .fromLTRB(math.min(left, right) + 0.0, 0, wide + 0.0, tall + 0.0);
  }
  return null;
}

final class PixelStats() {
  final plain = List.filled(256, 0);
  final smooth = List.filled(256, 0);
  final edge = List.filled(101, 0);
  final spread = List.filled(101, 0);
  final ink = <double>[];
  final place = <double>[];
  final tone = <int>[];
  int most = 0;

  Map<String, Object> toJson() => {
    'plain': plain,
    'smooth': smooth,
    'edge': edge,
    'spread': spread,
    'ink': ink,
    'place': place,
    'tone': tone,
    'most': most,
  };
}

final class _Mark() {
  double by = 0;
  int size = 0;
}

final class PixelJudge(
  final Bitmap want,
  final Bitmap got,
  final List<Rect> lines, {
  final List<Rect> boxes = const [],
  final double scale = 2,
}) {
  this : _text = Uint8List(want.width * want.height) {
    for (final line in lines) {
      final rect = _pixels(line, 1);
      for (var y = rect.top.toInt(); y < rect.bottom; y++) {
        final row = y * want.width;
        _text.fillRange(row + rect.left.toInt(), row + rect.right.toInt(), 1);
      }
    }
  }

  final Uint8List _text;
  final stats = PixelStats();
  final _marks = <String, Map<int, _Mark>>{};
  late final _a = want.bytes;
  late final _b = got.bytes;

  var _low = 0;
  var _high = 0;

  List<Spot> judge() {
    final (width, height) = (want.width, want.height);
    for (var y = 0; y < height; y++) {
      for (var x = 0; x < width; x++) {
        final at = (y * width + x) * 4;
        var gap = 0;
        for (var channel = 0; channel < 3; channel++) {
          final by = (_a[at + channel] - _b[at + channel]).abs();
          if (by > gap) gap = by;
        }
        if (gap == 0) continue;
        if (gap > stats.most) stats.most = gap;
        if (gap > offColour) _differs(x, y, gap);
        if (x.isEven && y.isEven) _blurs(x, y);
      }
    }
    return [..._spots(), ..._inks(), ..._tones()];
  }

  bool differsIn(Rect area) {
    final rect = _pixels(area, 0);
    var found = 0;
    for (var y = rect.top.toInt(); y < rect.bottom; y++) {
      for (var x = rect.left.toInt(); x < rect.right; x++) {
        final at = (y * want.width + x) * 4;
        for (var channel = 0; channel < 3; channel++) {
          final by = (_a[at + channel] - _b[at + channel]).abs();
          if (by <= offColour) continue;
          if (++found >= fewest) return true;
          break;
        }
      }
    }
    return false;
  }

  Rect _pixels(Rect rect, double more) => .fromLTRB(
    ((rect.left - more) * scale).floorToDouble().clamp(0, want.width * 1.0),
    ((rect.top - more) * scale).floorToDouble().clamp(0, want.height * 1.0),
    ((rect.right + more) * scale).ceilToDouble().clamp(0, want.width * 1.0),
    ((rect.bottom + more) * scale).ceilToDouble().clamp(0, want.height * 1.0),
  );

  void _open() {
    _low = 255;
    _high = 0;
  }

  void _range(Uint8List bytes, int x, int y, int by, int channel) {
    final width = want.width;
    final (top, bottom) = (
      math.max(0, y - by),
      math.min(want.height - 1, y + by),
    );
    final (left, right) = (math.max(0, x - by), math.min(width - 1, x + by));
    for (var row = top; row <= bottom; row++) {
      final end = (row * width + right) * 4 + channel;
      for (var at = (row * width + left) * 4 + channel; at <= end; at += 4) {
        final value = bytes[at];
        if (value < _low) _low = value;
        if (value > _high) _high = value;
      }
    }
  }

  int _unrest(int x, int y) {
    var most = 0;
    for (var channel = 0; channel < 3; channel++) {
      for (final bytes in [_a, _b]) {
        _open();
        _range(bytes, x, y, 2, channel);
        most = math.max(most, _high - _low);
      }
    }
    return most;
  }

  bool _along(int x, int y) =>
      _lined(x, y, 0, 1) && _runs(x, y, 1, 0) ||
      _lined(x, y, 1, 0) && _runs(x, y, 0, 1);

  bool _lined(int x, int y, int right, int down) {
    for (final way in const [-1, 1]) {
      final (nextX, nextY) = (x + way * right, y + way * down);
      if (nextX < 0 || nextX >= want.width) continue;
      if (nextY < 0 || nextY >= want.height) continue;
      final (at, next) = (
        (y * want.width + x) * 4,
        (nextY * want.width + nextX) * 4,
      );
      var same = true;
      for (var channel = 0; channel < 3; channel++) {
        for (final bytes in [_a, _b]) {
          final gap = bytes[at + channel] - bytes[next + channel];
          if (gap.abs() > _plain) same = false;
        }
      }
      if (same) return true;
    }
    return false;
  }

  bool _runs(int x, int y, int right, int down) {
    final start = (y * want.width + x) * 4;
    final step = (right + down * want.width) * 4;
    final (place, length) = right == 1 ? (x, want.width) : (y, want.height);
    for (var channel = 0; channel < 3; channel++) {
      for (final bytes in [_a, _b]) {
        final value = bytes[start + channel];
        var held = 1;
        for (final way in const [-1, 1]) {
          for (var away = 1; away <= 2 * _run; away++) {
            final next = place + way * away;
            if (next < 0 || next >= length) break;
            final by = bytes[start + way * away * step + channel] - value;
            if (by.abs() > _plain) break;
            held++;
          }
        }
        if (held < 2 * _run) return false;
      }
    }
    return true;
  }

  void _differs(int x, int y, int gap) {
    final unrest = _unrest(x, y);
    if (unrest <= _plain ||
        (unrest > _steady && _text[y * want.width + x] == 0 && _along(x, y))) {
      stats.plain[gap]++;
      _mark('colour', x, y, gap * 1.0);
      return;
    }
    if (unrest <= _steady) {
      stats.smooth[gap]++;
      if (gap > offSmooth) _mark('shade', x, y, gap * 1.0);
      return;
    }
    var worst = 0.0;
    final at = (y * want.width + x) * 4;
    for (var channel = 0; channel < 3; channel++) {
      var beyond = 0;
      for (final (bytes, value) in [
        (_a, _b[at + channel]),
        (_b, _a[at + channel]),
      ]) {
        _open();
        _range(bytes, x, y, 1, channel);
        beyond = math.max(beyond, math.max(value - _high, _low - value));
      }
      if (beyond <= _rough) continue;
      _open();
      _range(_a, x, y, 2, channel);
      _range(_b, x, y, 2, channel);
      worst = math.max(worst, (beyond - _rough) / (_high - _low));
    }
    if (worst == 0) return;
    stats.edge[(worst * 100).toInt()]++;
    if (worst > offEdge) _mark('edge', x, y, worst);
  }

  void _blurs(int x, int y) {
    final width = want.width;
    if (x < 4 || y < 4 || x >= width - 4 || y >= want.height - 4) return;
    for (var channel = 0; channel < 3; channel++) {
      var sum = 0;
      for (var row = y - 4; row <= y + 4; row++) {
        final end = (row * width + x + 4) * 4 + channel;
        for (var at = (row * width + x - 4) * 4 + channel; at <= end; at += 4) {
          sum += _a[at] - _b[at];
        }
      }
      final mean = sum.abs() / 81 - offSmooth;
      if (mean <= 0) continue;
      _open();
      _range(_a, x, y, 4, channel);
      _range(_b, x, y, 4, channel);
      final share = math.min(1.0, mean / math.max(1, _high - _low));
      stats.spread[(share * 100).toInt()]++;
      if (share > offSpread) _mark('spread', x, y, share);
    }
  }

  int _cellOf(int x, int y) => (y ~/ _cell) * 100000 + x ~/ _cell;

  void _mark(String kind, int x, int y, double by) {
    final held = (_marks[kind] ??= {})[_cellOf(x, y)] ??= _Mark();
    held
      ..by = math.max(held.by, by)
      ..size += 1;
  }

  Iterable<Spot> _spots() sync* {
    for (final MapEntry(key: kind, value: cells) in _marks.entries) {
      final left = {...cells.keys};
      while (left.isNotEmpty) {
        final open = [left.first];
        left.remove(open.first);
        Rect? where;
        var (by, size) = (0.0, 0);
        while (open.isNotEmpty) {
          final cell = open.removeLast();
          final (x, y) = (cell % 100000, cell ~/ 100000);
          final rect = Rect.fromLTWH(
            x * _cell / scale,
            y * _cell / scale,
            _cell / scale,
            _cell / scale,
          );
          where = where?.expandToInclude(rect) ?? rect;
          by = math.max(by, cells[cell]!.by);
          size += cells[cell]!.size;
          for (final next in const [
            1,
            -1,
            100000,
            -100000,
            99999,
            -99999,
            100001,
            -100001,
          ]) {
            if (left.remove(cell + next)) open.add(cell + next);
          }
        }
        if (size >= fewest) {
          yield (kind: kind, where: where!, by: by, size: size);
        }
      }
    }
  }

  Iterable<Spot> _inks() sync* {
    for (final line in lines) {
      final rect = _pixels(line, 0.5);
      if (rect.width < 2 || rect.height < 2) continue;
      final found = _ink(rect);
      if (found == null) continue;
      final (ink, away) = found;
      stats.ink.add(ink);
      stats.place.add(away);
      if (ink.abs() > offInk) {
        yield (kind: 'ink', where: line, by: ink, size: 0);
      }
      if (away > offPlace) {
        yield (kind: 'place', where: line, by: away, size: 0);
      }
    }
  }

  Iterable<Spot> _tones() sync* {
    for (final area in {...lines, ...boxes}) {
      final rect = _pixels(area, 0);
      final size = rect.width * rect.height;
      if (rect.width < 2 || rect.height < 2 || size > _small) continue;
      final counts = List.generate(6, (_) => Int32List(256));
      for (var y = rect.top.toInt(); y < rect.bottom; y++) {
        for (var x = rect.left.toInt(); x < rect.right; x++) {
          final at = (y * want.width + x) * 4;
          for (var channel = 0; channel < 3; channel++) {
            counts[channel][_a[at + channel]]++;
            counts[channel + 3][_b[at + channel]]++;
          }
        }
      }
      var tone = 0;
      for (var channel = 0; channel < 3; channel++) {
        for (final way in const [-1, 1]) {
          final [a, b] = [
            for (final from in const [0, 3]) _end(counts[channel + from], way),
          ];
          if (a != null && b != null) tone = math.max(tone, (a - b).abs());
        }
      }
      stats.tone.add(tone);
      if (tone > offColour) {
        yield (kind: 'tone', where: area, by: tone * 1.0, size: 0);
      }
    }
  }

  int? _end(Int32List count, int way) {
    var (first, held) = (-1, 0);
    for (
      var value = way > 0 ? 255 : 0;
      value >= 0 && value < 256;
      value -= way
    ) {
      if (count[value] > 0 && first < 0) first = value;
      held += count[value];
      if (held >= fewest) {
        return (value - first).abs() <= offColour ? value : null;
      }
    }
    return null;
  }

  (double, double)? _ink(Rect rect) {
    final counts = List.generate(3, (_) => Int32List(256));
    void each(void Function(int at, int x, int y) run) {
      for (var y = rect.top.toInt(); y < rect.bottom; y++) {
        for (var x = rect.left.toInt(); x < rect.right; x++) {
          run((y * want.width + x) * 4, x, y);
        }
      }
    }

    each((at, _, _) {
      for (var channel = 0; channel < 3; channel++) {
        counts[channel][want.bytes[at + channel]]++;
      }
    });
    final behind = [
      for (final count in counts) count.indexOf(count.reduce(math.max)),
    ];
    final sums = List.generate(3, (_) => List.filled(6, 0.0));
    each((at, x, y) {
      for (var channel = 0; channel < 3; channel++) {
        final held = sums[channel];
        for (final (index, image) in [want, got].indexed) {
          final ink = image.bytes[at + channel] - behind[channel];
          final from = index * 3;
          held[from] += ink;
          held[from + 1] += ink * x;
          held[from + 2] += ink * y;
        }
      }
    });
    final most = sums.reduce((a, b) => a[0].abs() > b[0].abs() ? a : b);
    final area = rect.width * rect.height;
    final plain = [
      for (final (channel, value) in behind.indexed) counts[channel][value],
    ].reduce(math.min);
    if (plain < area * 0.4 || most[0].abs() < area) return null;
    final off = (most[3] - most[0]).abs() / area < 0.7;
    final ink = off ? 0.0 : (most[3] - most[0]) / most[0];
    if (most[3].abs() < 1) return (ink, 0);
    final (dx, dy) = (
      most[4] / most[3] - most[1] / most[0],
      most[5] / most[3] - most[2] / most[0],
    );
    return (ink, math.sqrt(dx * dx + dy * dy) / scale);
  }
}
