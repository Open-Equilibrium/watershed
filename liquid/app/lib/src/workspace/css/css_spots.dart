import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_layout.dart';
import 'css_lines.dart';
import 'css_style.dart';
import 'css_value.dart';

const heldTag = '#held';

final _held = CssStyle(const {
  'display': 'block',
  'position': 'absolute',
  'pointer-events': 'none',
});

Box holdIn(Box inline) =>
    inline.held = Box(heldTag, const {}, _held)..parent = inline;

Offset ledBy(Box? inline, Size around, {Box? own}) {
  var by = Offset.zero;
  final boxes = [?own];
  for (var up = inline; up != null && up.flat; up = up.parent) {
    boxes.add(up);
  }
  for (final up in boxes) {
    if (up.style.position != 'relative') continue;
    double along(String near, String far, double basis) {
      final (first, last) = (up.style.map[near], up.style.map[far]);
      if (first != null && first != 'auto') return resolve(first, basis);
      return last == null || last == 'auto' ? 0 : -resolve(last, basis);
    }

    by += Offset(
      along('left', 'right', around.width),
      along('top', 'bottom', around.height),
    );
  }
  return by;
}

void lead(Box text, Size around, {required bool standing}) {
  final pieces = text.pieces!;
  for (final part in text.lines!.parts) {
    if (part.piece < 0) continue;
    final piece = pieces[part.piece];
    final host = piece.host;
    final by = piece.holds
        ? ledBy(host.parent, around, own: host)
        : ledBy(host, around);
    part.lead(standing ? Offset(by.dy, -by.dx) : by);
  }
}

Rect continued(Box inline, Box text, Rect rect) {
  final before = inline.anchor;
  if (before == null || identical(before, text)) return rect;
  final here = text.global;
  var whole = rect.expandToInclude((inline.global - here) & inline.size);
  for (final child in text.anchor!.children) {
    if (!child.isText && !child.base.loose && child.within(inline)) {
      whole = whole.expandToInclude((child.global - here) & child.size);
    }
  }
  return whole;
}

void placeHeld(Box text, LayoutHost host) {
  final parts = text.lines!.parts;
  final pieces = text.pieces!;
  for (final inline in text.inlines) {
    final held = inline.held;
    if (held == null) continue;
    final own = [
      for (final part in parts.whereType<BoxPart>())
        if (identical(pieces[part.piece].host, inline)) part.place,
    ];
    if (own.isEmpty) continue;
    final from = inline.border.topLeft + own.first.topLeft;
    final to = own.last.bottomRight + inline.border.bottomRight;
    final size = Size(
      (to.dx - from.dx).clamp(0, double.infinity),
      (to.dy - from.dy).clamp(0, double.infinity),
    );
    final layout = held.layout ??= BoxLayout(held, host);
    if (held.pulled != size) {
      held.pulled = size;
      layout.restyle(held);
    }
    held
      ..anchor = text
      ..pos = from;
    layout.compute(size.width, size.height);
  }
}

void placeSpots(Box text) {
  for (final part in text.lines!.parts.whereType<SpotPart>()) {
    final box = text.pieces![part.piece].host;
    final around = box.anchor;
    if (around == null || box.tag == heldTag) continue;
    final style = box.style;
    bool free(String near, String far) =>
        [near, far].every((side) => (style.map[side] ?? 'auto') == 'auto');
    final inline = style.display.startsWith('inline');
    final standing = part.stood != null;
    final rect = part.place;
    final back = inline ? part.back : text.style.rtl;
    final start = inline
        ? rect.topLeft
        : back && !standing
        ? Offset(text.size.width, part.fresh ? rect.top : rect.bottom)
        : standing
        ? Offset(part.fresh ? rect.right : rect.left, 0)
        : Offset(0, part.fresh ? rect.top : rect.bottom);
    final at = text.global + start - around.global + around.scroll;
    double margin(String side) =>
        resolve(style.map['margin-$side'], around.size.width);
    box.pos = Offset(
      free('left', 'right')
          ? standing || back
                ? at.dx - margin('right') - box.size.width
                : at.dx + margin('left')
          : box.pos.dx,
      free('top', 'bottom') ? at.dy + margin('top') : box.pos.dy,
    );
  }
}
