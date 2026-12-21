import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';

import 'css_adopt.dart';
import 'css_box.dart';
import 'css_content.dart';
import 'css_geometry.dart';
import 'css_hit.dart';
import 'css_ink.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_measure.dart';
import 'css_motion.dart';
import 'css_painter.dart';
import 'css_stacking.dart';
import 'css_style.dart';
import 'css_tree.dart';
import 'css_value.dart';

final class Scene extends ChangeNotifier {
  Scene(this.ink);

  final AppInk ink;
  late final measure = BoxMeasure(ink);
  late final _painter = ScenePainter(ContentPainter(measure));

  Box? root;
  BoxLayout? _layout;
  double now = 0;
  bool still = false;
  List<Box> movers = [];
  List<Box> canvases = [];
  List<Box> widgetBoxes = [];
  bool relayout = true;
  final _interned = <String, CssStyle>{};

  bool get heavy => root?.heavy ?? false;

  bool get moving => movers.any((box) => box.motion!.running);

  void update(Json tree) {
    final css = tree['css']! as Json;
    if (_interned.length > 4000) _interned.clear();
    final old = root;
    final next = boxesOf(tree, [
      for (final style in (css['styles']! as List).cast<Json>())
        _interned[jsonEncode(style)] ??= CssStyle(style),
    ]);
    if (old != null) adopt(old, next, now);
    root = next;
    movers = [];
    canvases = [];
    widgetBoxes = [];
    for (final box in next.all) {
      _move(box);
      if (box.canvas != null) canvases.add(box);
      if (box.isWidget) widgetBoxes.add(box);
    }
    arrange(next);
    if (old == null || _layout == null || !keepLayout(old, next)) {
      _layout = null;
      relayout = true;
    }
    notifyListeners();
  }

  void _move(Box box) {
    final style = box.base;
    if (style.list('animation-name').isEmpty &&
        style.list('transition-property').isEmpty) {
      box
        ..motion = null
        ..style = style;
      return;
    }
    movers.add(box);
    final motion = box.motion ??= Motion();
    box.style = motion.sample(style, now, still: still);
  }

  void step(double time) {
    now = time;
    var arranged = false;
    for (final box in movers) {
      final before = box.style;
      final motion = box.motion!;
      final next = motion.sample(box.base, now, still: still);
      if (identical(before, next)) continue;
      box.style = next;
      if (before.stacks != next.stacks || before.z != next.z) arranged = true;
      final deep =
          motion.touched.isEmpty ||
          motion.touched.any((name) => !compositing.contains(name));
      if (deep || box.shape) box.owner.record = null;
      if (deep && !box.shape && !same(before.layout, next.layout)) {
        box.layout?.restyle(box);
        _unsettle(box);
        relayout = true;
      }
      if (motion.touched.any(_inherits) ||
          deep && before.colour != next.colour) {
        _recolour(box, before, next);
      }
    }
    if (arranged) arrange(root!);
    notifyListeners();
  }

  void _unsettle(Box box) {
    var line = box.layout?.root.anchor;
    while (line != null) {
      line.layout?.dirty(line);
      line = line.layout?.root.anchor;
    }
  }

  static bool _inherits(String name) => name == 'color' || name == 'fill';

  void _recolour(Box box, CssStyle before, CssStyle next) {
    for (final child in box.children) {
      if (!child.isText) continue;
      final pieces = child.pieces!;
      for (var i = 0; i < pieces.length; i++) {
        if (!pieces[i].atomic && pieces[i].box == null) {
          pieces[i] = (
            text: pieces[i].text,
            style: next,
            box: null,
            atomic: false,
          );
        }
      }
      child
        ..style = next
        ..painter = null
        ..inked = null;
      if (relayout) {
        child.layout?.dirty(child);
        _unsettle(child);
      } else {
        measure.settle(child);
      }
    }
  }

  void forget() {
    for (final box in root?.all ?? const <Box>[]) {
      box
        ..painter = null
        ..inked = null
        ..layout = null
        ..record = null;
    }
    _layout = null;
    relayout = true;
    notifyListeners();
  }

  void painted() => notifyListeners();

  Size layout(double width) {
    final top = root!;
    final size = (_layout ??= BoxLayout(
      top,
      measure,
    )).compute(width, maxContent);
    relayout = false;
    for (final box in top.all) {
      box.record = null;
    }
    return Size(width, size.height);
  }

  void paint(PaintingContext context, Offset offset) =>
      _painter.paint(context, offset, root!);

  Box? hit(Offset at) => switch (root) {
    final root? => hitBox(root, at),
    null => null,
  };

  Offset toLocal(Box box, Offset at) => localTo(root!, box, at);
}
