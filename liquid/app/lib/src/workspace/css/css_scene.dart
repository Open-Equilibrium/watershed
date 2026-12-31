import 'dart:async';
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
import 'css_table.dart';
import 'css_timeline.dart';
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
  void Function()? hid;
  var _hiding = false;
  var _strays = false;
  List<Box> movers = [];
  final _unboxed = <Box>[];
  final _turned = <TableGrid>{};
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
  Rect? get band => _band;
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
    Matches matched() =>
        old == null ? (pairs: [], moved: []) : matchesOf(old, next);
    var matches = matched();
    var anew = old != null && !keeps(matches, kept.reused);
    if (anew) {
      kept.fresh = true;
      next = boxesOf(tree, styles, kept);
      kept.fresh = false;
      matches = matched();
    }
    ink.drawings = {
      for (final MapEntry(key: name, value: picture)
          in ((css['pictures'] as Json?) ?? const {}).entries)
        name: _drawings[jsonEncode(picture)] ??= _drawingOf(picture! as Json),
    };
    if (old != null) {
      adopt(matches, now);
      _release(old, next);
    }
    root = next;
    movers = [];
    _followers.clear();
    canvases = [];
    widgetBoxes = [];
    containers = [];
    drawings = [];
    _unboxed.clear();
    _follows = false;
    final all = next.all;
    for (final box in old?.all ?? const <Box>[]) {
      box.id = null;
    }
    kept.hold(all);
    final numbers = numbersOf(tree);
    for (final box in all) {
      if (box.unboxed.isEmpty) continue;
      for (final bare in box.unboxed) {
        bare.id = numbers[bare.origin];
        _move(bare..direct = []);
        if (bare.parent!.tag == unboxedTag) bare.parent!.direct.add(bare);
        _unboxed.add(bare);
      }
    }
    for (final box in all) {
      box.id = numbers[box.origin];
      final before = box.style;
      _move(box);
      if (before.hidden != box.style.hidden) _turn(box);
      box.through?.direct.add(box);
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
    _reseat();
    arrange(next);
    if (_strays || _straying) _handDown();
    if (anew) {
      _unlaid();
    } else if (old == null ||
        _layout == null ||
        !keepLayout(old, next, _unword)) {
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
      box.motion = null;
    } else {
      movers.add(box);
      box.motion ??= Motion();
      if (style.list('animation-timeline').any((held) => held is List)) {
        _followers.add(box);
      }
    }
    box.style = _styleOf(box);
  }

  CssStyle _styleOf(Box box, [Along? along]) {
    final style = switch (box.motion) {
      final motion? => motion.sample(
        box.base,
        now,
        still: still,
        along: along,
        given: box.given,
      ),
      null when box.tag == wordsTag => box.through!.style.bare,
      null => box.base,
    };
    final around = box.tag == unboxedTag ? box.parent! : box.through;
    final inside = around?.tag == unboxedTag && around!.style.hidden;
    return box.crowded || inside ? style.away : style;
  }

  bool get _straying => movers.any((box) => box.lent != null);

  void _handDown() {
    final boxes = _unboxed.followedBy(root!.all);
    for (var turned = true; turned;) {
      turned = false;
      for (final box in boxes) {
        final given = box.base.owns ? null : box.giver?.lent;
        if (box.isText || box.tag == wordsTag || given == box.given) continue;
        final seen = box.visible;
        box.given = given;
        if (box.motion != null) box.style = _styleOf(box);
        if (box.visible == seen) continue;
        turned = true;
        _shift(box);
      }
    }
    _strays = _straying;
  }

  final _followers = <Box>[];

  void scrolled() {
    if (_followers.isNotEmpty && !relayout) step(now);
  }

  Along _along(Box box) =>
      alongOf(box, (root: root, at: _from, view: view * scale, tall: tall));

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
    _tell();
    notifyListeners();
  }

  void _tell() {
    if (_hiding) hid?.call();
    _hiding = false;
  }

  void _sample(List<Box> movers) {
    var (arranged, handed) = (false, false);
    void show(Box box, [Along? along]) {
      final (before, seen) = (box.style, box.visible);
      final next = _styleOf(box, along);
      if (identical(before, next)) return;
      box.style = next;
      final shifted = box.visible != seen;
      handed |= shifted;
      if (box.tag == unboxedTag) {
        if (shifted) _shift(box);
        return box.direct.forEach(show);
      }
      final turned = before.hidden != next.hidden;
      _hiding |= turned || shifted;
      for (final child in box.children) {
        if (child.isText) child.style = next;
      }
      arranged |=
          turned ||
          before.stacks != next.stacks ||
          before.z != next.z ||
          before.positioned != next.positioned;
      final touched = box.motion?.touched ?? const {};
      final deep =
          turned ||
          touched.isEmpty ||
          touched.any((name) => !compositing.contains(name));
      if (deep || box.shape) _blot(box);
      if (deep && !box.shape && !same(before.layout, next.layout)) {
        if (box.flat || box.atomic && turned) {
          for (final line in _linesOf(box)) {
            _unword(line);
            line.layout?.restyle(line);
          }
          for (final inner in turned ? root!.all : const <Box>[]) {
            if (inner.within(box)) inner.layout?.restyle(inner);
          }
        } else {
          box.layout?.restyle(box);
          if (box.parent case final up? when box.tag == 'legend') {
            up.layout?.restyle(up);
          }
          _unsettle(box);
          relayout = true;
        }
        if (turned) _turn(box);
      }
      if (deep && !box.shape && !same(before.words, next.words)) _reword(box);
    }

    for (final box in movers) {
      show(box, _along(box));
    }
    _reseat();
    if (handed) _handDown();
    if (arranged) arrange(root!);
  }

  void _shift(Box box) {
    _hiding = true;
    if (box.tag != unboxedTag) return _blot(box);
    box.direct.where((inner) => inner.tag == wordsTag).forEach(_blot);
  }

  void _turn(Box box) {
    if (!isTablePart(box.base)) return;
    final around = box.chain.skipWhile((up) => isTablePart(up.base));
    if (around.firstOrNull?.grid case final grid?) _turned.add(grid);
  }

  void _reseat() {
    for (final grid in _turned) {
      for (final box in grid.crowd) {
        box
          ..crowded = false
          ..style = _styleOf(box);
      }
      grid.seat();
      for (final box in grid.crowd) {
        box.style = box.style.away;
      }
      for (final box in [
        grid.table,
        for (final cell in grid.cells) cell.box,
        ...grid.crowd,
      ]) {
        box.layout?.restyle(box);
      }
      _unsettle(grid.table);
      relayout = true;
    }
    _turned.clear();
  }

  void _blot(Box box) {
    box.owner.record = null;
    if (!box.shape || !_lent(box)) return;
    for (final held in root!.named.values) {
      if (held.tag == 'clipPath') held.shapeCache = null;
    }
    for (final svg in drawings) {
      svg.owner.record = null;
    }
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
      box.unlay();
    }
    _layout = null;
    relayout = true;
  }

  void painted() => notifyListeners();

  Size layout(double width) {
    _place(width);
    if (_followers.isNotEmpty) _sample(_followers);
    if (_hiding) scheduleMicrotask(_tell);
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
          box.visible &&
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
