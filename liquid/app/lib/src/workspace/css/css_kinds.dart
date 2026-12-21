import 'css_box.dart';
import 'css_value.dart';

const pressTypes = {'submit', 'reset', 'button'};
const tickTypes = {'checkbox', 'radio'};
const momentTypes = {'date', 'time', 'datetime-local', 'month', 'week'};
const _enclosed = {...pressTypes, ...momentTypes, 'color', 'hidden'};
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

  bool get isMoment => tag == 'input' && momentTypes.contains(kind);

  bool get isWidget => kit != null || isField;

  bool get replaced => isField || _pictured.contains(tag);

  bool get ticks => tag == 'input' && tickTypes.contains(kind);

  bool get writes =>
      tag == 'textarea' ||
      isField && tag == 'input' && !ticks && kind != 'range';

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
