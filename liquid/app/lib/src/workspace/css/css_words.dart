import 'css_box.dart';
import 'css_kinds.dart';

String labelOf(Box box) {
  for (final name in ['aria-label', 'alt', 'title', 'placeholder']) {
    if (box.word(name) case final label?) return label;
  }
  return wordsOf(box);
}

String wordsOf(Box box) {
  if (box.isText) {
    return [
      for (final piece in box.pieces!)
        piece.atomic ? wordsOf(piece.host) : piece.text,
    ].join().trim();
  }
  return [
    for (final child in box.children)
      if (!child.shape && child.props['aria-hidden'] == null) wordsOf(child),
  ].where((part) => part.isNotEmpty).join(' ');
}

bool unspoken(Box box) {
  for (Box? up = box; up != null; up = up.parent) {
    final hidden = up.props['aria-hidden'];
    if (hidden == true || hidden == 'true' || !up.style.visible) return true;
  }
  return false;
}

bool isRegion(Box box) => !box.acts && box.handler('onClick') == null;
