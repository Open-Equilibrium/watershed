import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_value.dart';

const pressTypes = {'submit', 'reset', 'button'};
const tickTypes = {'checkbox', 'radio'};
const momentTypes = {'date', 'time', 'datetime-local', 'month', 'week'};
const editorTag = '::-liquid-editor';
const sizeTag = '::-liquid-size';
const spinTag = '::-webkit-inner-spin-button';
const cancelTag = '::-webkit-search-cancel-button';
const indicatorTag = '::-webkit-calendar-picker-indicator';
const thumbTag = '::-webkit-slider-thumb';
const marksTag = '::-liquid-marks';
const chooserTag = '::file-selector-button';
const fileTag = '::-liquid-file';
const swatchTag = '::-webkit-color-swatch';
const _leaves = {editorTag, sizeTag, spinTag, cancelTag};
const caretGap = 1.0;
const _enclosed = {...pressTypes, ...momentTypes, 'color', 'file', 'hidden'};
const _pictured = {'img', 'canvas', 'svg', markerTag};
const _inert = {'button', 'input', 'select', 'textarea', 'option'};

extension BoxKinds on Box {
  String get kind => tag == 'input'
      ? '${props['type'] ?? 'text'}'.toLowerCase()
      : tag == 'select' && lists
      ? 'list'
      : tag;

  bool get lists => props['multiple'] == true || number(props['size'], 1) > 1;

  bool get isField => switch (tag) {
    'textarea' => true,
    'select' => !lists,
    'input' => !_enclosed.contains(kind),
    _ => false,
  };

  bool get isFile => tag == 'input' && kind == 'file';

  bool get isMoment => tag == 'input' && momentTypes.contains(kind);

  Rect? get handle {
    final plain =
        tag != 'textarea' && style.str('overflow-y', 'visible') == 'visible';
    if (style.str('resize', 'none') == 'none' || plain) return null;
    final corner = const Offset(15, 15) * style.zoom;
    final start = Offset(
      style.rtl ? inner.left : inner.right - corner.dx,
      inner.bottom - corner.dy,
    );
    return start & Size(corner.dx, corner.dy);
  }

  Box? get legend => tag != 'fieldset'
      ? null
      : children
            .where(
              (child) =>
                  child.tag == 'legend' &&
                  !child.style.hidden &&
                  !child.style.loose &&
                  !child.style.floats,
            )
            .firstOrNull;

  bool get slides => tag == 'input' && kind == 'range';

  bool get lined => kind == 'number' || kind == 'search';

  bool get replaced =>
      isField && !lined && !slides && !(ticks && children.isNotEmpty) ||
      _pictured.contains(tag) ||
      _leaves.contains(tag);

  bool get isPart => tag.startsWith('::') && tag != markerTag;

  Box get target => tag == wordsTag ? through! : host;

  Box get host => chain.firstWhere((up) => !up.isPart);

  Rect get fieldRect {
    final own = contentRect;
    if (slides) {
      final thumb = inside(thumbTag);
      if (thumb == null) return own;
      final at =
          (thumb.parent!.global - global) + thumb.parent!.contentRect.topLeft;
      final track = at & thumb.parent!.contentRect.size;
      final tall = (thumb.global - global) & thumb.size;
      return .fromLTRB(
        track.left,
        math.min(own.top, tall.top),
        track.right,
        math.max(own.bottom, tall.bottom),
      );
    }
    if (!writes) return own;
    Rect wider(Offset at, Size size) =>
        at & Size(size.width + caretGap + style.zoom, size.height);
    final editor = lined ? inside(editorTag) : null;
    if (editor == null) return wider(own.topLeft, own.size);
    return wider(editor.global - global, editor.size);
  }

  Box? inside(String part) =>
      all.where((inner) => inner.tag == part).firstOrNull;

  bool get ticks => tag == 'input' && tickTypes.contains(kind);

  bool get writes =>
      tag == 'textarea' ||
      isField && tag == 'input' && !ticks && kind != 'range';

  bool get links => tag == 'a' && props['href'] != null;

  String? get address {
    if (chain.any((up) => up.inert)) return null;
    final first = chain
        .where(
          (up) =>
              up.links ||
              up.acts ||
              const {'label', 'summary'}.contains(up.tag),
        )
        .firstOrNull;
    return first != null && first.links ? '${first.props['href']}' : null;
  }

  bool get presses => switch (tag) {
    'button' => true,
    'summary' => parent?.tag == 'details',
    'input' => pressTypes.contains(kind),
    _ => false,
  };

  bool get acts => presses || tag == 'input' || _inert.contains(tag);

  bool get inert => disabled && _inert.contains(tag);

  Iterable<Box> get chain sync* {
    for (Box? up = this; up != null; up = up.parent) {
      yield up;
    }
  }
}
