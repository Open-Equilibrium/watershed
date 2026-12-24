import 'css_control.dart';
import 'css_fitting.dart';
import 'css_kinds.dart';
import 'css_box.dart';
import 'css_motion.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

void adopt(Box old, Box next, double now) {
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
  _pair(old.children, next.children, now);
  if (old.inlines.isNotEmpty) _pair(old.inlines, next.inlines, now);
}

void _pair(List<Box> old, List<Box> next, double now) {
  final known = <(String, Object?), Box>{};
  final counts = <String, int>{};
  (String, Object?) name(Box box) {
    if (box.props['key'] case final key?) return (box.tag, 'key $key');
    return (box.tag, counts.update(box.tag, (n) => n + 1, ifAbsent: () => 0));
  }

  for (final box in old) {
    known[name(box)] = box;
  }
  counts.clear();
  for (final box in next) {
    if (known.remove(name(box)) case final match?) adopt(match, box, now);
  }
}

bool keepLayout(Box old, Box next) {
  final pairs = <(Box, Box)>[];
  bool walk(Box a, Box b) {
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
  var changed = false;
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
      ..columns = a.columns
      ..lines = a.lines
      ..node = a.node;
    if (a.layout case final layout?) {
      b.layout = layout;
      layout.boxes[a.node] = b;
    }
  }
  final renewed = Map<Box, Box>.identity()
    ..addEntries([for (final (a, b) in pairs) MapEntry(a, b)]);
  for (final (a, b) in pairs) {
    b.anchor = renewed[a.anchor];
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
