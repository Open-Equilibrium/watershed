import 'css_box.dart';
import 'css_kinds.dart';

void arrange(Box top) {
  bool visit(Box box, Box owner, Box context, [Box? run]) {
    final style = box.style;
    final layered =
        identical(box, top) ||
        !box.shape && !box.isText && (box.stacks || style.positioned);
    final stacks =
        identical(box, top) || !box.shape && !box.isText && box.stacks;
    box
      ..layered = layered
      ..owner = layered ? box : owner
      ..layers = []
      ..record = null
      ..run = run;
    if (layered && !identical(box, top)) context.layers.add(box);
    var heavy = box.isWidget || style.backdrop.isNotEmpty;
    final around = stacks ? box : context;
    final runs = <Box, (Box, Box, Box?)>{};
    (Box, Box, Box?) under(Box inner) =>
        runs[inner.parent] ?? (box.owner, around, null);
    for (final inline in box.inlines) {
      final (owner, context, run) = under(inline);
      final own = box.isText && (inline.stacks || inline.style.positioned);
      inline
        ..layered = own
        ..strip = own ? box : null
        ..run = run
        ..owner = own ? inline : owner
        ..layers = []
        ..record = null
        ..heavy = false;
      if (own) context.layers.add(inline);
      runs[inline] = own
          ? (inline, inline.stacks ? inline : context, inline)
          : (owner, context, run);
    }
    for (final child in box.children) {
      final (owner, context, run) = under(child);
      final deep = visit(child, owner, context, run);
      heavy = deep || heavy;
      for (var up = run; deep && up != null; up = up.run) {
        up.heavy = true;
      }
    }
    return box.heavy = heavy;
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
    box
      ..inlines.where((inline) => inline.layered).forEach(sort)
      ..children.forEach(sort);
  }

  sort(top);
}
