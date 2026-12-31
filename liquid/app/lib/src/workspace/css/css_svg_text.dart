import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_ink.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_svg_words.dart';
import 'css_value.dart';

const _sharp = 32.0;
const _tallest = 1024.0;

typedef SvgBrush = Paint? Function(Box owner, String name, Rect bounds);

typedef SvgSpan = ({
  Box owner,
  int index,
  int from,
  String text,
  Rect rect,
  int Function(Offset) offset,
});

typedef _Run = ({
  Shaped shaped,
  Box owner,
  Offset at,
  Matrix4? turn,
  Rect? part,
});

final _joined = RegExp(
  r'[\u0600-\u08ff\u0900-\u0dff\u1000-\u109f\u1780-\u17ff]',
);

final class SvgText(
  final TextShaper shaper,
  final Box box,
  final Size view, {
  final double scale = 1,
  final Offset away = .zero,
}) implements Bounded {
  late final SvgWords _words = SvgWords(box, view);

  String get words => _words.text;

  double _whole(double length, double scale) =>
      (length * scale).roundToDouble() / scale;

  double _shift(CssStyle style, double scale) {
    double whole(double length) => _whole(length, scale);
    final font = shaper.strut(style);
    final (up, down) = (whole(font.exactAscent), whole(font.exactDescent));
    return switch (style.str('dominant-baseline')) {
      'middle' =>
        box.style.n('x-height') / 2 * style.fontSize / box.style.fontSize,
      'central' => (up - down) / 2,
      'hanging' => up * 0.8,
      'mathematical' => up / 2,
      'text-before-edge' || 'text-top' => up,
      'text-after-edge' || 'text-bottom' || 'ideographic' => -down,
      _ => 0.0,
    };
  }

  double _back(Box owner, double wide) =>
      switch (owner.style.str('text-anchor')) {
        'middle' => wide / 2,
        'end' => wide,
        _ => 0.0,
      };

  late final List<_Run> _runs = _make();

  List<_Run> _make([Map<int, String>? letters]) {
    final made = <_Run>[];
    var (at, chunk) = (Offset.zero, 0);
    void anchor() {
      if (chunk >= made.length) return;
      final back = _back(made[chunk].owner, at.dx - made[chunk].at.dx);
      for (var index = chunk; index < made.length; index++) {
        final (:shaped, :owner, at: place, :turn, :part) = made[index];
        made[index] = (
          shaped: shaped,
          owner: owner,
          at: place.translate(-back, 0),
          turn: turn,
          part: part,
        );
      }
      chunk = made.length;
    }

    for (final group in _words.groups) {
      if (group.first.path case final path?) {
        anchor();
        at = _along(path, group, made, letters) ?? at;
        chunk = made.length;
        continue;
      }
      for (final part in group) {
        if (part.x != null || part.y != null) anchor();
        at = Offset(
          part.x ?? at.dx,
          part.y ?? at.dy,
        ).translate(part.dx, part.dy);
        final shaped = shaper.shape(part.text, part.owner.style);
        made.add((
          shaped: shaped,
          owner: part.owner,
          at: at,
          turn: null,
          part: null,
        ));
        at = at.translate(shaped.width, 0);
      }
    }
    anchor();
    return made;
  }

  Offset? _along(
    Box path,
    List<SvgPart> group,
    List<_Run> made,
    Map<int, String>? letters,
  ) {
    final target = shapeNamed(path, _named(path), null);
    if (target == null || !outlinedShapes.contains(target.tag)) return null;
    var line = pathOf(target, view);
    if (shapeMatrix(target, Offset.zero & view) case final matrix?) {
      line = line.transform(matrix.storage);
    }
    final pieces = line.computeMetrics().toList();
    final long = pieces.fold(0.0, (sum, piece) => sum + piece.length);
    if (long <= 0) return null;
    final given = number(target.props['pathLength']);
    final start = '${path.props['startOffset'] ?? 0}'.trim();
    var along = start.endsWith('%')
        ? lengthOf(start, long)
        : lengthOf(start, long) * (given > 0 ? long / given : 1);
    final shapes = [
      for (final part in group) shaper.shape(part.text, part.owner.style),
    ];
    final wide = [
      for (final (index, shape) in shapes.indexed)
        group[index].dx + shape.width,
    ].fold(0.0, (sum, width) => sum + width);
    along -= _back(group.first.owner, wide);
    var down = 0.0;
    ui.Tangent? tangent(double place) {
      var left = place;
      if (left < 0 || left > long) return null;
      for (final piece in pieces) {
        if (left <= piece.length) return piece.getTangentForOffset(left);
        left -= piece.length;
      }
      return pieces.last.getTangentForOffset(pieces.last.length);
    }

    for (final (index, part) in group.indexed) {
      along += part.dx;
      down += part.dy;
      final whole = shapes[index];
      final held = _joined.hasMatch(part.text);
      var from = 0;
      var space = false;
      for (final letter in part.text.characters) {
        final to = from + letter.length;
        final boxes = whole.paragraph.getBoxesForRange(from, to);
        from = to;
        if (letter == ' ') {
          space = true;
          continue;
        }
        if (boxes.isEmpty) continue;
        final (left, right) = (
          boxes.map((box) => box.left).reduce(math.min) - whole.lead,
          boxes.map((box) => box.right).reduce(math.max) - whole.lead,
        );
        final style = part.owner.style;
        final half = (right - left - style.tracking) / 2;
        final spot = tangent(along + left + half);
        if (spot == null) continue;
        letters?[made.length] = space ? ' $letter' : letter;
        made.add((
          shaped: held ? whole : shaper.shape(letter, style),
          owner: part.owner,
          at: Offset(held ? -left - half : -half, down),
          turn: .translationValues(spot.position.dx, spot.position.dy, 0)
            ..rotateZ(-spot.angle),
          part: held
              ? .fromLTRB(-half, -style.fontSize * 2, half, style.fontSize)
              : null,
        ));
        space = false;
      }
      along += whole.width;
    }
    final last = pieces.last;
    return last.getTangentForOffset(last.length)?.position;
  }

  String _named(Box path) =>
      '${path.props['href'] ?? ''}'.replaceFirst('#', '');

  Rect _local(_Run run) {
    final (:shaped, :owner, :at, turn: _, :part) = run;
    final base = at.dy + _shift(owner.style, scale);
    return part ??
        .fromLTRB(
          at.dx,
          base - _whole(shaped.exactAscent, scale),
          at.dx + shaped.width,
          base + _whole(shaped.exactDescent, scale),
        );
  }

  Rect _rectOf(_Run run) {
    final turn = run.turn;
    final rect = _local(run);
    return turn == null ? rect : MatrixUtils.transformRect(turn, rect);
  }

  @override
  late final Rect bounds =
      _runs.fold<Rect?>(null, (all, run) {
        final rect = _rectOf(run);
        return all?.expandToInclude(rect) ?? rect;
      }) ??
      .zero;

  Iterable<SvgSpan> spans(Matrix4 matrix, Rect clip) sync* {
    final path = _words.groups.any((group) => group.first.path != null);
    final letters = path ? <int, String>{} : null;
    final runs = path ? _make(letters) : _runs;
    for (final (index, run) in runs.indexed) {
      final owner = run.owner;
      final style = owner.style;
      bool visible(String kind) =>
          style.n('$kind-opacity', 1) > 0 &&
          style.map[kind] is! Map &&
          colourOf(style.map[kind])?.a != 0;
      if (!owner.visible ||
          !(fills(owner) && visible('fill') ||
              strokes(owner) &&
                  visible('stroke') &&
                  strokeOf(owner, view) > 0)) {
        continue;
      }
      final place = run.turn == null
          ? matrix
          : (matrix.clone()..multiply(run.turn!));
      final inverse = Matrix4.tryInvert(place);
      if (inverse == null) continue;
      final local = _local(run);
      final full = MatrixUtils.transformRect(place, local);
      final rect = full.intersect(clip);
      if (!full.isFinite ||
          rect.isEmpty ||
          !clip.contains(Offset(rect.center.dx, full.center.dy))) {
        continue;
      }
      final text = letters?[index] ?? run.shaped.text;
      int offset(Offset at) {
        final x = MatrixUtils.transformPoint(inverse, at).dx;
        if (run.turn != null) {
          return x < local.center.dx
              ? text.length - text.trimLeft().length
              : text.length;
        }
        return run.shaped.paragraph
            .getPositionForOffset(Offset(x - local.left + run.shaped.lead, 0))
            .offset;
      }

      var from = 0;
      var to = text.length;
      if (rect.left > full.left || rect.right < full.right) {
        if (run.turn != null || place[1] != 0 || place[4] != 0) continue;
        final left = offset(rect.centerLeft);
        final right = offset(rect.centerRight);
        from = math.min(left, right);
        to = math.max(left, right);
        if (from == to) continue;
      }
      yield (
        owner: owner,
        index: index,
        from: from,
        text: text.substring(from, to),
        rect: rect,
        offset: (at) => offset(at).clamp(from, to) - from,
      );
    }
  }

  Box? reached(Offset at) {
    for (final run in _runs.reversed) {
      if (run.owner.visible && _rectOf(run).contains(at)) {
        return run.owner;
      }
    }
    return null;
  }

  void paint(Canvas canvas, SvgBrush brush) {
    if (words.isEmpty) return;
    final selected = box.selection;
    var index = 0;
    for (final run in _runs) {
      final range = selected?[index++];
      if (!run.owner.visible) continue;
      canvas.save();
      if (run.turn case final turn?) canvas.transform(turn.storage);
      if (run.part case final part?) canvas.clipRect(part);
      if (range != null) {
        final ink = Paint()..color = pickedInk;
        final rect = _local(run);
        if (run.turn != null) {
          canvas.drawRect(rect, ink);
        } else {
          for (final area in run.shaped.paragraph.getBoxesForRange(
            range.start,
            range.end,
          )) {
            canvas.drawRect(
              Rect.fromLTRB(
                area.left,
                rect.top,
                area.right,
                rect.bottom,
              ).shift(Offset(rect.left - run.shaped.lead, 0)),
              ink,
            );
          }
        }
      }
      _paint(canvas, run, brush);
      canvas.restore();
    }
  }

  void _paint(Canvas canvas, _Run run, SvgBrush brush) {
    final (:shaped, :owner, :at, turn: _, part: _) = run;
    final matrix = canvas.getTransform();
    final (across, down) = (matrix[1], matrix[5]);
    final (left, top) = (matrix[12] + away.dx, matrix[13] + away.dy);
    final flat = across.abs() < 1e-6 && matrix[4].abs() < 1e-6 && down != 0;
    final grown = math.sqrt((matrix[0] * down - across * matrix[4]).abs());
    final base = at.dy + _shift(owner.style, grown > 0 ? grown : 1);
    final along = matrix[0].abs() < 1e-6 && down.abs() < 1e-6;
    final (lean, start) = along ? (matrix[4], left) : (down, top);
    final slip = box.style.transformed ? 1e-4 : 0.0;
    final level = flat || along && lean != 0
        ? ((start + lean * base - slip).roundToDouble() - start) / lean
        : base;
    final eased = shaper.ink.eased(matrix);
    final most = _tallest / math.max(owner.style.fontSize, 1e-6);
    final by = grown > _sharp ? math.max(1.0, math.min(grown, most)) : 1.0;
    final style = by > 1 ? owner.style.enlarged(by) : owner.style;
    for (final name in paintOrder(owner.style)) {
      final paint = brush(owner, name, bounds);
      if (paint == null) continue;
      final plain = paint.shader == null && paint.style == .fill;
      final large = by > 1 && paint.shader == null;
      if (large) {
        canvas
          ..save()
          ..scale(1 / by);
        paint.strokeWidth *= by;
      }
      shaper
          .shape(
            shaped.text,
            large ? style : owner.style,
            colour: plain ? paint.color : null,
            brush: plain ? null : paint,
          )
          .paint(canvas, (Offset(at.dx, level) + eased) * (large ? by : 1));
      if (large) canvas.restore();
    }
  }
}
