import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_svg_shape.dart';
import 'css_svg_words.dart';
import 'css_value.dart';

typedef SvgBrush = Paint? Function(Box owner, String name, Rect bounds);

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

final class SvgText {
  SvgText(this.shaper, this.box, this.view);

  final TextShaper shaper;
  final Box box;
  final Size view;

  late final SvgWords _words = SvgWords(box, view);

  String get words => _words.text;

  double _shift(CssStyle style, double scale) {
    double whole(double length) => (length * scale).roundToDouble() / scale;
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

  late final List<_Run> _runs = () {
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
        at = _along(path, group, made) ?? at;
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
  }();

  Offset? _along(Box path, List<SvgPart> group, List<_Run> made) {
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
      for (final letter in part.text.characters) {
        final to = from + letter.length;
        final boxes = whole.paragraph.getBoxesForRange(from, to);
        from = to;
        if (boxes.isEmpty || letter == ' ') continue;
        final (left, right) = (
          boxes.map((box) => box.left).reduce(math.min) - whole.lead,
          boxes.map((box) => box.right).reduce(math.max) - whole.lead,
        );
        final style = part.owner.style;
        final half = (right - left - style.tracking) / 2;
        final spot = tangent(along + left + half);
        if (spot == null) continue;
        made.add((
          shaped: held ? whole : shaper.shape(letter, style),
          owner: part.owner,
          at: Offset(held ? -left - half : -half, down),
          turn: Matrix4.translationValues(spot.position.dx, spot.position.dy, 0)
            ..rotateZ(-spot.angle),
          part: held
              ? Rect.fromLTRB(-half, -style.fontSize * 2, half, style.fontSize)
              : null,
        ));
      }
      along += whole.width;
    }
    final last = pieces.last;
    return last.getTangentForOffset(last.length)?.position;
  }

  String _named(Box path) =>
      '${path.props['href'] ?? ''}'.replaceFirst('#', '');

  Rect _rectOf(_Run run) {
    final (:shaped, :owner, :at, :turn, :part) = run;
    final base = at.dy + _shift(owner.style, 1);
    final rect =
        part ??
        Rect.fromLTRB(
          at.dx,
          base - shaped.exactAscent,
          at.dx + shaped.width,
          base + shaped.exactDescent,
        );
    return turn == null ? rect : MatrixUtils.transformRect(turn, rect);
  }

  late final Rect bounds =
      _runs.fold<Rect?>(null, (all, run) {
        final rect = _rectOf(run);
        return all?.expandToInclude(rect) ?? rect;
      }) ??
      Rect.zero;

  Box? reached(Offset at) {
    for (final run in _runs.reversed) {
      if (_rectOf(run).contains(at)) return run.owner;
    }
    return null;
  }

  void paint(Canvas canvas, SvgBrush brush) {
    if (words.isEmpty) return;
    for (final run in _runs) {
      if (!run.owner.style.visible) continue;
      canvas.save();
      if (run.turn case final turn?) canvas.transform(turn.storage);
      if (run.part case final part?) canvas.clipRect(part);
      _paint(canvas, run, brush);
      canvas.restore();
    }
  }

  void _paint(Canvas canvas, _Run run, SvgBrush brush) {
    final (:shaped, :owner, :at, turn: _, part: _) = run;
    final matrix = canvas.getTransform();
    final (across, down, top) = (matrix[1], matrix[5], matrix[13]);
    final flat = across.abs() < 1e-6 && matrix[4].abs() < 1e-6 && down != 0;
    final grown = math.sqrt((matrix[0] * down - across * matrix[4]).abs());
    final base = at.dy + _shift(owner.style, grown > 0 ? grown : 1);
    final level = flat
        ? ((top + down * base).roundToDouble() - top) / down
        : base;
    for (final name in paintOrder(owner.style)) {
      final paint = brush(owner, name, bounds);
      if (paint == null) continue;
      final plain = paint.shader == null && paint.style == PaintingStyle.fill;
      shaper
          .shape(
            shaped.text,
            owner.style,
            colour: plain ? paint.color : null,
            brush: plain ? null : paint,
          )
          .paint(canvas, Offset(at.dx, level));
    }
  }
}

Rect? boundsOf(Box box, Rect view, [Rect? Function(Box text)? worded]) {
  if (undrawnShapes.contains(box.tag) || box.style.display == 'none') {
    return null;
  }
  switch (box.tag) {
    case 'text':
      final held = box.shapeCache;
      return worded?.call(box) ?? (held is SvgText ? held.bounds : null);
    case 'g' || 'use' || 'svg':
      final inner = box.tag == 'svg' ? innerView(box, view) : null;
      Rect? whole;
      for (final child in box.children) {
        var part = boundsOf(child, inner?.view ?? view, worded);
        if (part == null) continue;
        if (shapeMatrix(child, inner?.view ?? view) case final matrix?) {
          part = MatrixUtils.transformRect(matrix, part);
        }
        if (inner != null) part = MatrixUtils.transformRect(inner.matrix, part);
        whole = whole?.expandToInclude(part) ?? part;
      }
      return whole;
    default:
      return outlinedShapes.contains(box.tag)
          ? pathOf(box, view.size).getBounds()
          : null;
  }
}
