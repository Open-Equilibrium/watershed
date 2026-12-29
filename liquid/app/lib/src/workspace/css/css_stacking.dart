import 'css_box.dart';
import 'css_kinds.dart';

void arrange(Box top) {
  final contexts = Map<Box, Box>.identity();
  final seen = Set<Box>.identity();
  (Box, Box) around(Box child, Box owner, Box context) =>
      switch (child.parent) {
        final up? when up.flat => (up.owner, contexts[up]!),
        _ => (owner, context),
      };
  bool visit(Box box, Box above, Box beyond) {
    seen.add(box);
    final (owner, context) = around(box, above, beyond);
    final own = !box.shape && !box.isText;
    final hidden = own && box.style.hidden;
    final stacks = identical(box, top) || hidden || own && box.stacks;
    final layered = stacks || own && box.style.positioned;
    box
      ..layered = layered
      ..owner = layered ? box : owner
      ..layers = []
      ..reach = null
      ..record = null;
    final inner = stacks ? box : context;
    if (layered && !hidden && !identical(box, top)) context.layers.add(box);
    var heavy = box.isField || box.style.backdrop.isNotEmpty;
    if (box.flat) {
      contexts[box] = inner;
      return box.heavy = heavy;
    }
    if (box.pieces == null) {
      for (final inline in box.inlines) {
        inline.owner = box.owner;
      }
    }
    for (final piece in box.pieces ?? const <Piece>[]) {
      if (piece.kind != .close && !seen.contains(piece.host)) {
        if (piece.kind == .text) continue;
        heavy = visit(piece.host, box.owner, inner) || heavy;
      }
    }
    void reach(Box? up) {
      if (up == null || !up.flat || seen.contains(up)) return;
      reach(up.parent);
      heavy = visit(up, box.owner, inner) || heavy;
    }

    for (final child in box.children) {
      reach(child.parent);
      if (!seen.contains(child)) {
        heavy = visit(child, box.owner, inner) || heavy;
      }
    }
    box.heavy = heavy;
    for (var up = box.parent; heavy && up != null && up.flat; up = up.parent) {
      up.heavy = true;
    }
    return heavy;
  }

  visit(top, top, top);
  void sort(Box box) {
    if (box.layers.length > 1) {
      final places = {
        for (final (index, layer) in box.layers.indexed) layer: index,
      };
      box.layers.sort((a, b) {
        final by = (a.z ?? 0).compareTo(b.z ?? 0);
        return by != 0 ? by : places[a]!.compareTo(places[b]!);
      });
    }
    box.inlines.forEach(sort);
    box.children.forEach(sort);
  }

  sort(top);
}
