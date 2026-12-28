import 'css_box.dart';
import 'css_kinds.dart';
import 'css_svg_shape.dart';

String labelOf(Box box) {
  for (final name in ['aria-label', 'alt', 'title', 'placeholder']) {
    if (box.word(name) case final label?) return label;
  }
  return titleOf(box) ?? wordsOf(box);
}

String? titleOf(Box box) {
  if (box.tag != 'svg') return null;
  final title = box.children.where((child) => child.tag == 'title').firstOrNull;
  final words = [
    for (final child in title?.children ?? const <Box>[]) child.props['text'],
  ].join().trim();
  return words.isEmpty ? null : words;
}

String wordsOf(Box box) {
  if (box.isText) {
    return [for (final piece in box.pieces!) spokenOf(piece, box.parent)]
        .join()
        .trim();
  }
  return [
    for (final child in box.children)
      if (!child.shape && !unspoken(child, box)) wordsOf(child),
  ].where((part) => part.isNotEmpty).join(' ');
}

String spokenOf(Piece piece, [Box? within]) {
  if (unspoken(piece.host, within)) return ' ';
  if (piece.holds) return wordsOf(piece.host);
  return piece.text.isEmpty || piece.host.style.visible ? piece.text : ' ';
}

bool unspoken(Box box, [Box? within]) => box.chain
    .takeWhile((up) => !identical(up, within))
    .any(
      (up) =>
          undrawn(up) || const {true, 'true'}.contains(up.props['aria-hidden']),
    );

bool isRegion(Box box) => !box.acts && box.handler('onClick') == null;
