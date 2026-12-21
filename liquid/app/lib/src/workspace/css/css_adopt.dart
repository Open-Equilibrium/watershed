import 'css_box.dart';
import 'css_motion.dart';
import 'css_value.dart';

void adopt(Box old, Box next, double now) {
  next
    ..token = old.token
    ..scroll = old.scroll
    ..motion = old.motion
    ..drawing = old.drawing
    ..child = old.child;
  if (next.shape && same(old.props, next.props)) {
    next.shapeCache = old.shapeCache;
  }
  if (old.motion == null && next.base.list('transition-property').isNotEmpty) {
    next.motion = Motion();
  }
  next.motion?.retarget(old.base, next.base, now);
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
        a.isText != b.isText ||
        (a.kit == null) != (b.kit == null)) {
      return false;
    }
    pairs.add((a, b));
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
    if (a.kit != null && !same(a.kit, b.kit)) return false;
    if (!same(a.style.layout, b.style.layout) ||
        !same(a.props['width'], b.props['width']) ||
        !same(a.props['height'], b.props['height']) ||
        !same(a.props['src'], b.props['src'])) {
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
      ..painter = a.painter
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

bool _sameText(Box a, Box b) {
  final (old, next) = (a.pieces!, b.pieces!);
  if (old.length != next.length || !identical(a.base, b.base)) return false;
  for (var i = 0; i < old.length; i++) {
    if (old[i].text != next[i].text ||
        !identical(old[i].style, next[i].style)) {
      return false;
    }
  }
  return true;
}
