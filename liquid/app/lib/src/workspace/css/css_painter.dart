import 'dart:math' as math;

import 'package:flutter/rendering.dart';

import 'css_background.dart';
import 'css_border.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_clip.dart';
import 'css_columns.dart';
import 'css_content.dart';
import 'css_control.dart';
import 'css_decor.dart';
import 'css_filter.dart';
import 'css_geometry.dart';
import 'css_glass.dart';
import 'css_ink.dart';
import 'css_record.dart';
import 'css_seen.dart';
import 'css_space.dart';
import 'css_style.dart';
import 'css_svg.dart';
import 'css_svg_effects.dart';
import 'css_transform.dart';
import 'css_value.dart';

const _margin = 2000.0;
const _unchanged = ColorFilter.matrix([
  ...[1, 0, 0, 0, 0],
  ...[0, 1, 0, 0, 0],
  ...[0, 0, 1, 0, 0],
  ...[0, 0, 0, 1, 1e-6],
]);

final class ScenePainter(final ContentPainter content) {
  Slice? _inColumn;

  bool _shown(Box box) => _inColumn?.starts(box) ?? true;

  AppInk get ink => content.ink;
  late Box _root;
  Rect? _seen;
  var _full = false;

  void _over(Rect? seen, void Function() paint) {
    final outer = _seen;
    _seen = seen;
    try {
      paint();
    } finally {
      _seen = outer;
    }
  }

  void paint(
    PaintingContext context,
    Offset offset,
    Box root, {
    Rect? seen,
    bool full = false,
  }) {
    _root = root;
    _full = full;
    _seen = full ? null : seen?.shift(offset);
    final grouped = root.layers.any((layer) => layer.style.blend != null);
    ink.paint(context, (context, _) => _group(context, offset, root, grouped));
  }

  void _group(PaintingContext context, Offset at, Box box, bool grouped) {
    if (!grouped || box.heavy) return _content(context, at, box);
    context.canvas.saveLayer(null, Paint());
    _content(context, at, box);
    context.canvas.restore();
  }

  void _context(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    if (style.opacity <= 0 && !box.heavy) return;
    if (style.deepens) {
      return _over(null, () => _space(context, at, box));
    }
    if (turnedAway(box)) return;
    final matrix = boxMatrix(box);
    if (matrix == null) return _effects(context, at, box);
    if (!inverts(matrix)) return;
    final seat = at + seated(box);
    _over(unmoved(_seen, matrix, seat), () {
      context.pushTransform(
        box.heavy,
        seat,
        matrix,
        (context, at) => _effects(context, at, box),
      );
    });
  }

  void _space(PaintingContext context, Offset at, Box root) {
    for (final plane in planesOf(root)) {
      final box = plane.box;
      void paint(PaintingContext context, Offset at) => box.style.deepens
          ? _content(context, at, box)
          : _effects(context, at, box);
      context.pushTransform(box.heavy, at, plane.matrix, (context, at) {
        if (plane.shape(at) case final shape?) {
          context.pushClipPath(
            box.heavy,
            .zero,
            shape.getBounds(),
            shape,
            (context, _) => paint(context, at),
            clipBehavior: .hardEdge,
          );
        } else {
          paint(context, at);
        }
      });
    }
  }

  void _effects(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    void clipped(PaintingContext context, Offset at) {
      final path = clipPath(box, at & box.size);
      if (path != null && (namedClip(box, box.rect)?.worded ?? false)) {
        return _named(context, at, box, (effects, space) {
          effects.clip(
            context.canvas,
            box,
            space,
            () => ink.beneath(null, () => _filtered(context, at, box)),
          );
        });
      }
      if (path == null) return _filtered(context, at, box);
      context.pushClipPath(
        box.heavy,
        .zero,
        path.getBounds(),
        path,
        (context, _) => _filtered(context, at, box),
      );
    }

    void masked(PaintingContext context, Offset at) {
      if (!SvgEffects.masking(box) || box.heavy) return clipped(context, at);
      void shape() => _named(context, at, box, (effects, space) {
        paintMask(
          context.canvas,
          at & box.size,
          box,
          ink,
          (canvas, id, mode) => effects.masked(canvas, box, id, mode, space),
        );
      });
      cutBy(context.canvas, shape, () => clipped(context, at));
    }

    if (_veil(style) >= 1 && style.blend == null) return masked(context, at);
    if (box.heavy) {
      _over(_seen?.shift(-at), () {
        context.pushOpacity(at, (style.opacity * 255).round(), masked);
      });
      return;
    }
    if (style.blend == null &&
        box.visible &&
        !box.flat &&
        box.children.isEmpty &&
        box.drawing == null &&
        box.bitmap == null &&
        box.tag != 'img' &&
        paintsOf(style) == 1 &&
        controlOf(box) == null &&
        !outlined(style) &&
        style.list('box-shadow').isEmpty &&
        style.filters.isEmpty &&
        !style.masked &&
        style.clip.isEmpty) {
      final rect = snapped(at & box.size, seatOf(box) - at);
      paintDecor(context.canvas, ink, rect, box, alpha: style.opacity);
      return;
    }
    context.canvas.saveLayer(
      null,
      Paint()
        ..color = .fromRGBO(0, 0, 0, _veil(style))
        ..blendMode = style.blend ?? .srcOver,
    );
    masked(context, at);
    context.canvas.restore();
  }

  void _named(
    PaintingContext context,
    Offset at,
    Box box,
    void Function(SvgEffects effects, SvgSpace space) paint,
  ) {
    final zoom = box.style.zoom;
    final area = Offset.zero & box.size / zoom;
    final painter = SvgPainter(box, content.measure.shaper, view: area);
    final place = Matrix4.translationValues(at.dx, at.dy, 0)
      ..scaleByDouble(zoom, zoom, 1, 1);
    final here = Matrix4.fromFloat64List(context.canvas.getTransform())
      ..translateByDouble(at.dx, at.dy, 0, 1);
    final back = Matrix4.tryInvert(here);
    if (back == null) return;
    _over(null, () {
      ink.beneath(
        placeOf(_root, box).multiplied(back),
        () => paint(painter.effects, (bounds: area, view: area, place: place)),
      );
    });
  }

  bool _folded(CssStyle style) =>
      style.opacity < 1 &&
      !style.masked &&
      changes(style.filters) &&
      !style.filters.any(
        (filter) =>
            (filter! as List).first == 'drop-shadow' || namesFilter(filter),
      );

  double _veil(CssStyle style) => _folded(style) ? 1 : style.opacity;

  void _filtered(PaintingContext context, Offset at, Box box) {
    final filters = box.style.filters;
    if (filters.isEmpty) return _backed(context, at, box);
    _over(spilt(_seen, filters), () => _through(context, at, box, filters));
  }

  void _through(
    PaintingContext context,
    Offset at,
    Box box,
    List<Object?> filters,
  ) {
    final style = box.style;
    if (filters.any(namesFilter) && !box.heavy) {
      return _named(context, at, box, (effects, space) {
        effects.filter(
          context.canvas,
          box,
          filters,
          space,
          () => ink.beneath(null, () => _content(context, at, box)),
        );
      });
    }
    final space = ink.upright(placeOf(_root, box).storage);
    final parts = [
      ...filters,
      if (_folded(style)) ['opacity', style.opacity],
    ];
    final colours = tints(parts);
    final filter = colours == null ? imageFilter(parts, space) : null;
    if (box.heavy) {
      if (colours != null) return _tinted(context, at, box, colours);
      if (filter == null) return _backed(context, at, box);
      void turned(
        PaintingContext context,
        Matrix4? by,
        void Function(PaintingContext context) paint,
      ) => by == null
          ? paint(context)
          : context.pushTransform(true, .zero, by, (c, _) => paint(c));
      return turned(context, space.undo, (context) {
        context.pushLayer(
          ImageFilterLayer(imageFilter: filter),
          (context, at) =>
              turned(context, space.redo, (c) => _backed(c, at, box)),
          at,
        );
      });
    }
    final canvas = context.canvas;
    void Function() content = () => _content(context, at, box);
    if (filters.any((raw) => (raw! as List).first == 'drop-shadow')) {
      content = ink.kept(canvas, content);
    }
    for (final raw in filters) {
      if (raw case ['drop-shadow', num x, num y, num blur, final colour]) {
        canvas
          ..save()
          ..translate(x.toDouble(), y.toDouble());
        space.layer(
          canvas,
          Paint()
            ..imageFilter = blurred(blur, space)
            ..colorFilter = .mode(
              colourOf(colour) ?? const Color(0x00000000),
              .srcIn,
            ),
          content,
        );
        canvas.restore();
      }
    }
    for (final colour in (colours ?? const []).reversed) {
      canvas.saveLayer(null, Paint()..colorFilter = colour);
    }
    if (filter == null) {
      content();
      for (final _ in colours ?? const <ColorFilter>[]) {
        canvas.restore();
      }
      return;
    }
    space.layer(canvas, Paint()..imageFilter = filter, content);
  }

  void _tinted(
    PaintingContext context,
    Offset at,
    Box box,
    List<ColorFilter> colours,
  ) {
    if (colours.isEmpty) return _backed(context, at, box);
    context.pushColorFilter(
      .zero,
      colours.last,
      (context, _) =>
          _tinted(context, at, box, colours.sublist(0, colours.length - 1)),
    );
  }

  void _backed(PaintingContext context, Offset at, Box box) {
    final filters = box.style.backdrop;
    if (!changes(filters) || !box.visible) {
      final grouped = box.layers.any((layer) => layer.style.blend != null);
      return _group(context, at, box, grouped);
    }
    final shape = box.style.shape(at & box.size);
    context.pushClipRRect(true, .zero, shape.outerRect, shape, (context, _) {
      context.pushLayer(GlassLayer(filters, at & box.size), (_, _) {}, .zero);
    });
    if (!_holdsGlass(box)) return _content(context, at, box);
    context.pushColorFilter(
      .zero,
      _unchanged,
      (context, _) => _content(context, at, box),
    );
  }

  static bool _holdsGlass(Box box) => box.layers.any(
    (layer) => changes(layer.style.backdrop) || _holdsGlass(layer),
  );

  bool _fits(Record? held, Box box, Rect? seen) =>
      held != null &&
      (held.seen == null || seen != null && holds(held.seen!, seen)) &&
      (held.space == null ||
          ink.upright(placeOf(_root, box).storage).matches(held.space!));

  Record _record(Box box, Offset at) {
    final slice = _inColumn;
    final reach = reachOf(box);
    var seen = _seen?.shift(-at);
    if (seen != null && reach != null) seen = seen.intersect(reach);
    final wide = seen?.inflate(math.min(seen.shortestSide, _margin) / 2);
    final all = wide == null || reach != null && holds(wide, reach);
    Record made([Slice? slice]) => recordOf(
      box,
      content,
      placeOf(_root, box),
      slice: slice,
      seen: all ? null : wide,
      full: _full,
    );
    if (!identical(slice?.strip, box)) {
      final held = box.record;
      if (_fits(held, box, seen)) return held!;
      return box.record = made();
    }
    final columns = box.columns!;
    if (box.record == null) {
      box.record = (self: const [], flow: const [], space: null, seen: null);
      columns.forget();
    }
    final records = columns.records;
    final held = records[slice!.column];
    if (_fits(held, box, seen)) return held!;
    release(held);
    return records[slice.column] = made(slice);
  }

  void _content(PaintingContext context, Offset at, Box box) {
    final record = unseen(box, at, _seen) ? null : _record(box, at);
    final layers = box.style.deepens
        ? box.layers.where((layer) => !identical(layer.parent, box))
        : box.layers;
    final below = layers.takeWhile((layer) => (layer.z ?? 0) < 0);
    if (record != null) _draw(context, at, record.self);
    for (final layer in below) {
      _layer(context, at, box, layer);
    }
    if (record != null) _draw(context, at, record.flow);
    for (final layer in layers.skipWhile((layer) => (layer.z ?? 0) < 0)) {
      _layer(context, at, box, layer);
    }
    if (record != null && box.clips) content.bars(context.canvas, at, box);
  }

  void _draw(PaintingContext context, Offset at, List<Entry> entries) {
    for (final entry in entries) {
      switch (entry) {
        case Drawn(:final picture):
          context.canvas
            ..save()
            ..translate(at.dx, at.dy)
            ..drawPicture(picture)
            ..restore();
        case Live(:final box, at: final place, :final clips):
          _clipped(
            context,
            at,
            clips,
            box.heavy,
            (context) => _live(context, at + place, entry),
          );
      }
    }
  }

  void _clipped(
    PaintingContext context,
    Offset at,
    List<BoxClip> clips,
    bool heavy,
    void Function(PaintingContext context) paint,
  ) {
    if (clips.isEmpty) return paint(context);
    final (box, place) = clips.first;
    final shape = clipShape(box, at + place);
    context.pushClipRRect(
      heavy,
      .zero,
      shape.outerRect,
      shape,
      (context, _) => _clipped(context, at, clips.sublist(1), heavy, paint),
    );
  }

  void _layer(PaintingContext context, Offset at, Box owner, Box layer) {
    if (layer.cutBy != null) return;
    final clips = <BoxClip>[];
    final start = owner.global;
    for (var up = layer.anchor; up != null; up = up.anchor) {
      if (up.clips && up.within(owner)) {
        clips.insert(0, (up, up.global - start));
      }
      if (identical(up, owner)) break;
    }
    if (_inColumn case final slice? when identical(slice.strip, owner)) {
      switch (slice.of(layer)) {
        case .none:
          return;
        case .some:
          clips.insert(0, slice.band);
        case .all:
      }
    }
    final place = at + layer.global - start + stuck(layer);
    var seen = _seen;
    if (!_full) {
      for (final (box, by) in clips) {
        seen = cutTo(seen, box, at + by);
      }
    }
    if (_plain(layer) && unseen(layer, place, seen)) return;
    _over(seen, () {
      _clipped(
        context,
        at,
        clips,
        layer.heavy,
        (context) => layer.columns != null
            ? _columns(context, place, layer, layer.columns!)
            : layer.stacks
            ? _context(context, place, layer)
            : _content(context, place, layer),
      );
    });
  }

  bool _plain(Box layer) =>
      layer.layers.isEmpty &&
      !inSpace(layer) &&
      !layer.style.deepens &&
      layer.style.filters.isEmpty &&
      boxMatrix(layer) == null;

  void _columns(
    PaintingContext context,
    Offset at,
    Box strip,
    ColumnStrip columns,
  ) {
    if (strip.visible) paintRules(context.canvas, ink, at, strip);
    final outside = _inColumn;
    try {
      for (var column = 0; column < columns.used; column++) {
        _inColumn = Slice(strip, column);
        columns.moved = columns.offset(column);
        _content(context, at + columns.moved, strip);
      }
    } finally {
      columns.moved = .zero;
      _inColumn = outside;
    }
  }

  void _live(PaintingContext context, Offset at, Live entry) {
    final box = entry.box;
    if (entry.back) content.back(context.canvas, at, box);
    if (!entry.front) return;
    content.content(context.canvas, at, box);
    if (box.child case final child? when box.isField && _shown(box)) {
      box.childPlace = fieldPlace(box, child, content.measure.shaper);
      void paint(PaintingContext context, Offset at) =>
          context.paintChild(child, at + box.childPlace);
      if (!box.writes) return paint(context, at);
      final shape = box.tag == 'textarea'
          ? clipShape(box, at)
          : RRect.fromRectAndRadius(box.fieldRect.shift(at), .zero);
      context.pushClipRRect(
        child.needsCompositing,
        .zero,
        shape.outerRect,
        shape,
        (context, _) => paint(context, at),
      );
    }
  }
}
