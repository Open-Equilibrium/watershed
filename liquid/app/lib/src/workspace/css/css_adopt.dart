import 'css_control.dart';
import 'css_fitting.dart';
import 'css_kinds.dart';
import 'css_box.dart';
import 'css_motion.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

typedef Matches = ({List<(Box, Box)> pairs, List<Box> moved});

Matches matchesOf(Box old, Box next) {
  final (made, moved) = (<(Box, Box)>[], <Box>[]);
  final taken = Set<Box>.identity();
  Object? number(Box box) => box.props['key'];
  late final elsewhere = {
    for (final box in old.all)
      if (number(box) case final number?) (box.tag, number): box,
  };
  void match(Box? old, Box next) {
    if (old != null) made.add((old, next));
    if (identical(old, next)) return;
    void among(List<Box> old, List<Box> next) {
      if (next.isEmpty) return;
      final counts = <Object, int>{};
      (Object, int) name(Box box) {
        final name = (box.tag, number(box));
        return (name, counts.update(name, (n) => n + 1, ifAbsent: () => 0));
      }

      final beside = {for (final box in old) name(box): box};
      counts.clear();
      for (final box in next) {
        final near = beside[name(box)];
        final found = near ?? elsewhere[(box.tag, number(box))];
        final free = found != null && taken.add(found);
        if (free && near == null) moved.add(found);
        match(free ? found : null, box);
      }
    }

    among(old?.children ?? const [], next.children);
    among(old?.inlines ?? const [], next.inlines);
    among(old?.unboxed ?? const [], next.unboxed);
  }

  match(old, next);
  return (pairs: made, moved: moved);
}

void adopt(Matches matches, double now) {
  for (final (old, next) in matches.pairs) {
    if (!identical(old, next)) _adopt(old, next, now);
  }
}

void _adopt(Box old, Box next, double now) {
  next
    ..token = old.token
    ..scroll = old.scroll * (next.base.zoom / old.base.zoom)
    ..bar = old.bar
    ..touch = old.touch
    ..picked = old.picked
    ..pulled = old.pulled
    ..motion = old.motion
    ..given = old.given
    ..drawing = old.drawing
    ..bitmap = old.bitmap
    ..child = old.child;
  if (outlinedShapes.contains(next.tag) &&
      same(old.props, next.props) &&
      sameOutline(old, next)) {
    next.shapeCache = old.shapeCache;
  }
  if (old.motion == null && next.base.list('transition-property').isNotEmpty) {
    next.motion = Motion();
  }
  next.motion?.retarget(old.base, next.base, now);
  if (next.glide != null) next.motion ??= Motion();
  next.motion?.glide(next.glide, next.base, now);
}

bool keeps(Matches matches, Set<Box> reused) {
  if (matches.moved.any((old) => old.chain.any(reused.contains))) return false;
  var found = 0;
  for (final (old, next) in matches.pairs) {
    if (identical(old, next)) {
      found++;
    } else if (reused.contains(old) || reused.contains(next)) {
      return false;
    }
  }
  return found == reused.length;
}

bool keepLayout(Box old, Box next, void Function(Box) remeasure) {
  final pairs = <(Box, Box)>[];
  final held = <Box>[];
  bool walk(Box a, Box b) {
    if (identical(a, b)) {
      held.add(a);
      return true;
    }
    if (a.tag != b.tag ||
        a.children.length != b.children.length ||
        a.inlines.length != b.inlines.length ||
        a.isText != b.isText) {
      return false;
    }
    pairs.add((a, b));
    for (final (index, inline) in a.inlines.indexed) {
      pairs.add((inline, b.inlines[index]));
    }
    if (a.shape) return true;
    for (var i = 0; i < a.children.length; i++) {
      if (!walk(a.children[i], b.children[i])) return false;
    }
    return true;
  }

  if (!walk(old, next)) return false;
  final edited = <Box>[];
  var changed = held.any((box) => !same(box.placedBefore, box.tabled));
  for (final (a, b) in pairs) {
    if (a.isText && !_sameText(a, b)) {
      if (a.layout == null ||
          a.layout != old.layout ||
          a.drawn.singleOrNull?.kind != .text ||
          b.drawn.singleOrNull?.kind != .text) {
        return false;
      }
      edited.add(b);
    }
    if (!same(a.choosing, b.choosing)) return false;
    if (a.style.zoom != b.style.zoom ||
        !same(a.style.layout, b.style.layout) ||
        controlOf(a) != null && !same(a.style.words, b.style.words) ||
        !same(a.tabled, b.tabled) ||
        a.slides && shareOf(a) != shareOf(b) ||
        fittedWords(a) != fittedWords(b) ||
        _sizing.any((name) => !same(a.props[name], b.props[name]))) {
      changed = true;
    }
  }
  if (changed) return false;
  if (edited.isNotEmpty) {
    for (final (a, b) in pairs) {
      if (a.style != b.style || !same(a.props, b.props)) return false;
    }
  }
  for (final (a, b) in pairs) {
    b
      ..size = a.size
      ..pos = a.pos
      ..content = a.content
      ..border = a.border
      ..padding = a.padding
      ..inset = a.inset
      ..gone = a.gone
      ..columns = a.columns
      ..lines = a.lines
      ..basis = a.basis
      ..node = a.node
      ..window = a.window;
    if (a.layout case final layout?) {
      b.layout = layout;
      layout.boxes[a.node] = b;
    }
  }
  final renewed = Map<Box, Box>.identity()
    ..addEntries([for (final (a, b) in pairs) MapEntry(a, b)]);
  for (final (a, b) in pairs) {
    b.anchor = renewed[a.anchor] ?? a.anchor;
  }
  for (final box in held.expand((box) => box.all)) {
    box.anchor = renewed[box.anchor] ?? box.anchor;
  }
  edited.forEach(remeasure);
  return true;
}

const _sizing = {
  'width',
  'height',
  'src',
  'size',
  'rows',
  'cols',
  'widest',
  'plain',
};

bool _sameText(Box a, Box b) {
  final (old, next) = (a.drawn, b.drawn);
  if (!same(a.parent!.leading?.words, b.parent!.leading?.words)) return false;
  if (old.length != next.length) return false;
  if (!same(a.parent!.style.words, b.parent!.style.words)) return false;
  for (final (index, piece) in old.indexed) {
    final other = next[index];
    if (piece.kind != other.kind ||
        piece.edge != other.edge ||
        piece.text != other.text ||
        !same(piece.look?.words, other.look?.words) ||
        !same(piece.host.style.words, other.host.style.words)) {
      return false;
    }
  }
  return true;
}
