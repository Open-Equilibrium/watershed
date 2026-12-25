import 'css_control.dart';
import 'css_fitting.dart';
import 'css_kinds.dart';
import 'css_box.dart';
import 'css_motion.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

void adopt(Box old, Box next, double now, {bool reopened = false}) {
  if (identical(old, next)) return;
  next
    ..token = old.token
    ..scroll = old.scroll * (next.base.zoom / old.base.zoom)
    ..bar = old.bar
    ..touch = old.touch
    ..picked = old.picked
    ..pulled = old.pulled
    ..motion = old.motion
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
  for (final (before, after) in _matches(old, next, reopened)) {
    adopt(before, after, now, reopened: reopened);
  }
}

Iterable<(Box, Box)> _matches(Box old, Box next, bool reopened) => [
  ..._among(old.children, next.children, reopened),
  if (old.inlines.isNotEmpty) ..._among(old.inlines, next.inlines, reopened),
];

List<(Box, Box)> _among(List<Box> old, List<Box> next, bool reopened) {
  final known = <(Object, int), Box>{};
  final counts = <Object, int>{};
  (Object, int) name(Box box) {
    final name = (box.tag, reopened ? null : box.props['key']);
    return (name, counts.update(name, (n) => n + 1, ifAbsent: () => 0));
  }

  for (final box in old) {
    known[name(box)] = box;
  }
  counts.clear();
  return [
    for (final box in next)
      if (known.remove(name(box)) case final match?) (match, box),
  ];
}

bool pairs(Box old, Box next, Set<Box> reused, {bool reopened = false}) {
  var found = 0;
  bool alike(Box a, Box b) {
    if (identical(a, b)) {
      found++;
      return true;
    }
    if (reused.contains(a) || reused.contains(b)) return false;
    return _matches(a, b, reopened).every((pair) => alike(pair.$1, pair.$2));
  }

  return alike(old, next) && found == reused.length;
}

bool keepLayout(Box old, Box next) {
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
  var changed = held.any((box) => !same(box.placedBefore, box.tabled));
  for (final (a, b) in pairs) {
    if (a.isText && !_sameText(a, b)) return false;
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
      ..node = a.node;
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
