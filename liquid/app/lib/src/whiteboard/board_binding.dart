import 'dart:math' as math;
import 'dart:ui';

import '../rust/api/drawing.dart';
import 'board.dart';

typedef Bound = ({BridgeAnchor anchor, Offset at});

bool bindable(BridgeElement element) =>
    isStored(element) &&
    element.kind == BridgeElementKind.shape &&
    (element.shape == BridgeShape.rectangle ||
        element.shape == BridgeShape.ellipse);

Offset anchorPoint(BridgeElement target, BridgeAnchor anchor) {
  final frame = frameOf(target);
  return turned(
    target,
    frame.center +
        Offset(anchor.x * frame.width / 2, anchor.y * frame.height / 2),
  );
}

Bound? _boundAt(BridgeElement target, Offset at, double reach) {
  final frame = frameOf(target);
  if (!bindable(target) || frame.width == 0 || frame.height == 0) return null;
  final local = unturned(target, at) - frame.center;
  final u = local.dx / (frame.width / 2), v = local.dy / (frame.height / 2);
  final norm = target.shape == BridgeShape.ellipse
      ? math.sqrt(u * u + v * v)
      : math.max(u.abs(), v.abs());
  if (norm == 0) return null;
  final anchor = BridgeAnchor(element: target.id!, x: u / norm, y: v / norm);
  final on = anchorPoint(target, anchor);
  return (on - at).distance <= reach ? (anchor: anchor, at: on) : null;
}

({BridgeBinding binding, Offset from, Offset to}) bindArrow(
  List<BridgeElement> elements,
  Offset from,
  Offset to,
  double reach,
) {
  final start = _bindAt(elements, from, reach);
  final end = _bindAt(elements, to, reach);
  return (
    binding: BridgeBinding(start: start?.anchor, end: end?.anchor),
    from: start?.at ?? from,
    to: end?.at ?? to,
  );
}

Bound? _bindAt(List<BridgeElement> elements, Offset at, double reach) {
  for (final target in elements.reversed) {
    if (!bindable(target)) continue;
    final bound = _boundAt(target, at, reach);
    if (bound != null) return bound;
  }
  return null;
}

BridgeElement? centreShapeAt(List<BridgeElement> elements, Offset at) {
  for (final target in elements.reversed) {
    if (bindable(target) && frameOf(target).contains(unturned(target, at))) {
      return target;
    }
  }
  return null;
}

BridgeElement? centreShapeOf(List<BridgeElement> elements, String? id) =>
    id == null
    ? null
    : elements.where((element) => element.id == id).firstOrNull;

BridgeBinding keptBindings(BridgeBinding binding, Set<String> held) =>
    BridgeBinding(
      start: held.contains(binding.start?.element) ? binding.start : null,
      end: held.contains(binding.end?.element) ? binding.end : null,
      centredIn: held.contains(binding.centredIn) ? binding.centredIn : null,
    );

List<BridgeElement> settled(List<BridgeElement> elements) {
  final byId = {
    for (final element in elements)
      if (element.id != null) element.id!: element,
  };
  return [for (final element in elements) _settled(element, byId)];
}

BridgeElement _settled(BridgeElement element, Map<String, BridgeElement> byId) {
  final binding = element.binding;
  if (element.kind == BridgeElementKind.text) {
    final box = binding.centredIn == null ? null : byId[binding.centredIn];
    if (box == null) return element;
    final center = frameOf(box).center;
    return copyElement(
      element,
      id: element.id,
      x: center.dx - element.w / 2,
      y: center.dy - element.h / 2,
    );
  }
  final bound =
      element.kind == BridgeElementKind.shape &&
      element.shape == BridgeShape.line &&
      (binding.start != null || binding.end != null);
  if (!bound) return element;
  final start = _endAt(
    binding.start,
    byId,
    turned(element, Offset(element.x, element.y)),
  );
  final end = _endAt(
    binding.end,
    byId,
    turned(element, Offset(element.x + element.w, element.y + element.h)),
  );
  return copyElement(
    element,
    id: element.id,
    x: start.dx,
    y: start.dy,
    w: end.dx - start.dx,
    h: end.dy - start.dy,
    rotation: 0,
  );
}

Offset _endAt(
  BridgeAnchor? anchor,
  Map<String, BridgeElement> byId,
  Offset current,
) {
  if (anchor == null) return current;
  final target = byId[anchor.element];
  return target == null ? current : anchorPoint(target, anchor);
}
