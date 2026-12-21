import 'css_box.dart';
import 'css_kinds.dart';

void arrange(Box top) {
  bool visit(Box box, Box owner, Box context) {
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
      ..record = null;
    for (final inline in box.inlines) {
      inline.owner = box.owner;
    }
    if (layered && !identical(box, top)) context.layers.add(box);
    var heavy = box.isWidget || style.backdrop.isNotEmpty;
    for (final child in box.children) {
      heavy = visit(child, box.owner, stacks ? box : context) || heavy;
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
    box.children.forEach(sort);
  }

  sort(top);
}
