import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' show Picture;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';

import 'css_adopt.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_content.dart';
import 'css_crossed.dart';
import 'css_geometry.dart';
import 'css_hit.dart';
import 'css_ink.dart';
import 'css_layers.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_measure.dart';
import 'css_motion.dart';
import 'css_painter.dart';
import 'css_snap.dart';
import 'css_stacking.dart';
import 'css_style.dart';
import 'css_svg.dart';
import 'css_svg_shape.dart';
import 'css_tree.dart';
import 'css_value.dart';

const _wide = 1e6;

final class Scene(final AppInk ink) extends ChangeNotifier {
  late final measure = BoxMeasure(ink);
  late final _painter = ScenePainter(ContentPainter(measure));

  Box? root;
  BoxLayout? _layout;
  double scale = 1;
  double now = 0;
  bool still = false;
  void Function(Box box, Milestone moment)? happened;
  List<Box> movers = [];
  List<Box> canvases = [];
  List<Box> widgetBoxes = [];
  List<Box> containers = [];
  List<Box> drawings = [];
  bool _follows = false;
  bool relayout = true;
  double view = 0;
  double tall = 0;
  double _from = 0;
  bool full = false;
  Rect? _band;
  final snapped = <Object, Snap>{};
  bool Function(Box box)? drifting;
  final _interned = <String, CssStyle>{};
  final _styles = Expando<CssStyle>();
  final kept = KeptBoxes();
  final _drawings = <String, Drawing>{};

  bool get heavy => root?.heavy ?? false;

  bool get moving => movers.any(
    (box) =>
        box.motion!.running && !_rests(box) || box.motion!.happened.isNotEmpty,
  );

  bool _rests(Box box) {
    if (!box.shape || box.id != null || relayout) return false;
    var host = box;
    while (host.shape) {
      if (host.style.display == 'none') return true;
      host = host.parent!;
    }
    if (host.parent case final img? when img.tag == 'img') host = img;
    final place = placed(root!, host, host.rect);
    return place.bottom < _from || place.top > _from + view * scale;
  }

  void update(Json tree) {
    final css = tree['css']! as Json;
    scale = number(css['scale'], 1);
    if (_interned.length > 4000) _interned.clear();
    final old = root;
    final styles = [
      for (final style in (css['styles']! as List).cast<Json>())
        _styles[style] ??= _interned[jsonEncode(style)] ??= CssStyle(style),
    ];
    kept.reused.clear();
    var next = boxesOf(tree, styles, kept);
    var anew = old != null && !pairs(old, next, kept.reused);
    if (anew) {
      kept.fresh = true;
      next = boxesOf(tree, styles, kept);
      kept.fresh = false;
    }
    ink.drawings = {
      for (final MapEntry(key: name, value: picture)
          in ((css['pictures'] as Json?) ?? const {}).entries)
        name: _drawings[jsonEncode(picture)] ??= _drawingOf(picture! as Json),
    };
    if (old != null) {
      adopt(old, next, now);
      _release(old, next);
    }
    root = next;
    movers = [];
    _followers.clear();
    canvases = [];
    widgetBoxes = [];
    containers = [];
    drawings = [];
    _follows = false;
    final all = next.all;
    for (final box in old?.all ?? const <Box>[]) {
      box.id = null;
    }
    kept.hold(all);
    final numbers = numbersOf(tree);
    for (final box in all) {
      box.id = numbers[box.origin];
      final before = box.style;
      _move(box);
      anew |=
          !identical(before, box.style) &&
          (!same(before.layout, box.style.layout) ||
              !same(before.words, box.style.words)) &&
          ((box.layout ?? box.anchor) != null ||
              _linesOf(box).any((line) => line.lines != null));
      if (box.shape && !outlinedShapes.contains(box.tag)) box.shapeCache = null;
      if (box.canvas != null) canvases.add(box);
      if (box.isField) widgetBoxes.add(box);
      if (box.contains) containers.add(box);
      if (box.tag == 'svg') drawings.add(box);
      _follows |=
          const {'fixed', 'sticky'}.contains(box.base.position) ||
          box.base.list('background-attachment').contains('fixed');
    }
    arrange(next);
    if (anew) {
      _unlaid();
    } else if (old == null || _layout == null || !keepLayout(old, next)) {
      _layout = null;
      relayout = true;
    }
    if (measure.view != view * scale) relayout = true;
    notifyListeners();
  }

  static void _release(Box gone, [Box? next]) {
    final kept = Set<Object>.identity();
    for (final box in next?.all ?? const <Box>[]) {
      kept.addAll([?box.bitmap, ?box.drawing?.$1]);
    }
    for (final box in gone.all) {
      box
        ..record = null
        ..columns?.forget();
      final (bitmap, drawing) = (box.bitmap, box.drawing?.$1);
      if (!kept.contains(bitmap)) bitmap?.clear();
      if (!kept.contains(drawing)) drawing?.dispose();
    }
  }

  void redraw(Box canvas, (Picture, bool) drawing) {
    canvas.drawing?.$1.dispose();
    canvas
      ..drawing = drawing
      ..owner.record = null;
    painted();
  }

  @override
  void dispose() {
    if (root case final root?) _release(root);
    root = null;
    super.dispose();
  }

  Drawing _drawingOf(Json picture) {
    final styles = (picture['css']! as Json)['styles']! as List;
    final page = boxesOf(picture, [
      for (final style in styles.cast<Json>()) CssStyle(style),
    ]);
    return SvgDrawing(page.all.firstWhere((box) => box.tag == 'svg'), ink);
  }

  void _move(Box box) {
    if (box.isText) {
      box.style = box.parent!.style;
      return;
    }
    final style = box.base;
    if (box.glide == null &&
        style.list('animation-name').isEmpty &&
        style.list('transition-property').isEmpty) {
      box
        ..motion = null
        ..style = style;
      return;
    }
    movers.add(box);
    final motion = box.motion ??= Motion();
    if (style.list('animation-timeline').any((held) => held is List)) {
      _followers.add(box);
    }
    box.style = motion.sample(style, now, still: still);
  }

  final _followers = <Box>[];

  void scrolled() {
    if (_followers.isNotEmpty && !relayout) step(now);
  }

  double? Function(List<Object?> timeline) _along(Box box) => (timeline) {
    final [who, axis] = timeline;
    Box? up = who == 'self' ? box : null;
    if (who == 'nearest') {
      up = box.anchor;
      while (up != null && !up.style.scrolls) {
        up = up.anchor;
      }
    }
    if (who == 'self' && !box.style.scrolls) return null;
    final stands = (up ?? root)?.style.vertical ?? false;
    final down = axis == 'y' || axis == (stands ? 'inline' : 'block');
    if (up == null) {
      final range = down ? tall - view * scale : 0.0;
      return range > 0 ? (_from / range).clamp(0.0, 1.0) : null;
    }
    final (range, at) = (up.scrollRange, up.scroll);
    final far = down ? range.height : range.width;
    return far > 0
        ? ((down ? at.dy : at.dx).abs() / far).clamp(0.0, 1.0)
        : null;
  };

  void step(double time) {
    now = time;
    _sample(movers);
    for (final box in movers) {
      final due = box.motion!.happened.toList();
      box.motion!.happened.clear();
      for (final moment in due) {
        happened?.call(box, moment);
      }
    }
    notifyListeners();
  }

  void _sample(List<Box> movers) {
    var arranged = false;
    for (final box in movers) {
      final before = box.style;
      final motion = box.motion!;
      final next = motion.sample(
        box.base,
        now,
        still: still,
        along: _along(box),
      );
      if (identical(before, next)) continue;
      box.style = next;
      for (final child in box.children) {
        if (child.isText) child.style = next;
      }
      if (before.stacks != next.stacks || before.z != next.z) arranged = true;
      final deep =
          motion.touched.isEmpty ||
          motion.touched.any((name) => !compositing.contains(name));
      if (deep || box.shape) box.owner.record = null;
      if (box.shape && _lent(box)) {
        for (final held in root!.named.values) {
          if (held.tag == 'clipPath') held.shapeCache = null;
        }
        for (final svg in drawings) {
          svg.owner.record = null;
        }
      }
      if (deep && !box.shape && !same(before.layout, next.layout)) {
        if (box.flat) {
          _linesOf(box).forEach(_unword);
        } else {
          box.layout?.restyle(box);
          _unsettle(box);
          relayout = true;
        }
      }
      if (deep && !box.shape && !same(before.words, next.words)) _reword(box);
    }
    if (arranged) arrange(root!);
  }

  bool _lent(Box shape) {
    for (Box? up = shape; up != null && up.shape; up = up.parent) {
      if (up.props['id'] != null) return true;
    }
    return false;
  }

  void resized(Box box) {
    box.layout?.restyle(box);
    _unsettle(box);
    relayout = true;
    notifyListeners();
  }

  void _unsettle(Box box) {
    for (var root = box.layout?.root; root != null;) {
      final line = root.anchor ?? _linesOf(root).firstOrNull;
      line
        ?..flow = null
        ..layout?.dirty(line);
      root = line?.layout?.root;
    }
  }

  void _reword(Box box) {
    for (final child in box.children) {
      if (child.isText) _unword(child);
    }
    if (box.node < 0) _linesOf(box).forEach(_unword);
  }

  static List<Box> _linesOf(Box inline) {
    var around = inline.parent;
    while (around != null && around.flat) {
      around = around.parent;
    }
    return [
      for (final part in around?.children ?? const <Box>[])
        if (part.pieces?.any((piece) => piece.host == inline) ?? false) part,
    ];
  }

  void _unword(Box line) {
    line.flow = null;
    line.layout?.dirty(line);
    _unsettle(line);
    relayout = true;
  }

  void forget() {
    measure.shaper.clear();
    _unlaid();
    notifyListeners();
  }

  void _unlaid() {
    for (final box in root?.all ?? const <Box>[]) {
      box
        ..flow = null
        ..basis = null
        ..lines = null
        ..layout = null
        ..record = null;
    }
    _layout = null;
    relayout = true;
  }

  void painted() => notifyListeners();

  Size layout(double width) {
    _place(width);
    if (_followers.isNotEmpty) _sample(_followers);
    if (relayout) _place(width);
    for (final box in root!.all) {
      if (box.base.snaps != null) _snap(box);
      box
        ..reach = null
        ..record = null;
    }
    return Size(width, tall);
  }

  void _place(double width) {
    final top = root!;
    if (measure.view != view * scale) {
      measure.view = view * scale;
      if (top.all.any((box) => box.crosses)) _unlaid();
    }
    final size = (_layout ??= BoxLayout(
      top,
      measure,
    )).compute(width, view > 0 ? view * scale : maxContent);
    tall = layRooms(top, measure, _held(top, size), view * scale, _from);
    _look(top);
    relayout = false;
  }

  Size _held(Box root, Size size) {
    final out = root.all.any(
      (box) =>
          box.style.position == 'fixed' &&
          identical(box.anchor, root) &&
          box.style.visible &&
          box.pos.dy + box.size.height > size.height,
    );
    return Size(
      size.width,
      out ? math.max(size.height, view * scale) : size.height,
    );
  }

  void _look(Box root) =>
      root.window = (from: _from, view: view * scale, tall: tall);

  void _snap(Box box) {
    if (drifting?.call(box) ?? false) return;
    final held = snapped.remove(box.token);
    final (:at, across: _, down: _) = snapped[box.token] =
        snapOf(
          box,
          box.scroll,
          box.scroll,
          across: held?.across,
          down: held?.down,
        ) ??
        (at: box.scroll, across: null, down: null);
    box.scroll = at;
  }

  void paint(PaintingContext context, Offset offset) =>
      _painter.paint(context, offset, root!, seen: _band, full: full);

  void look(double top, double bottom, double most) {
    from = top;
    final band = _band;
    if (band != null && band.top <= top && band.bottom >= bottom) return;
    final room = math.max(bottom - top, 0) / 2;
    _band = .fromLTRB(
      -_wide,
      top - room,
      _wide,
      math.max(bottom, top + most) + room,
    );
    if (band != null) painted();
  }

  Box? hit(Offset at) => switch (root) {
    final root? => _reached(root, hitBox(root, at, whole)),
    null => null,
  };

  Rect get whole => Offset.zero & Size(root?.size.width ?? 0, tall);

  Box? get modal => root?.modal;

  bool open(Box box) => switch (modal) {
    final modal? => box.within(modal),
    null => true,
  };

  Box? _reached(Box root, Box? hit) => hit == null || open(hit) ? hit : root;

  set from(double top) {
    if (top == _from) return;
    _from = top;
    final root = this.root;
    if (root == null || relayout) return;
    _look(root);
    scrolled();
    if (moveRooms(root, tall, top) || _follows) painted();
  }

  Offset toLocal(Box box, Offset at) => localTo(root!, box, at);
}
