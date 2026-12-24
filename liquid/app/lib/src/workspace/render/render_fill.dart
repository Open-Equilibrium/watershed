import '../css/css_box.dart';
import '../css/css_control.dart';
import '../css/css_input.dart';
import '../css/css_kinds.dart';
import '../css/css_value.dart';

const _shapes = {
  'date': (r'\d{4,6}-\d\d-\d\d', '2026-12-31'),
  'time': (r'\d\d:\d\d(:\d\d(\.\d{1,3})?)?', '18:30'),
  'datetime-local': (
    r'\d{4,6}-\d\d-\d\dT\d\d:\d\d(:\d\d(\.\d{1,3})?)?',
    '2026-12-31T18:30',
  ),
  'month': (r'\d{4,6}-\d\d', '2026-12'),
  'week': (r'\d{4,6}-W\d\d', '2026-W53'),
  'color': (r'#[0-9a-fA-F]{6}', '#1f6feb'),
};

bool fill(CssInput input, Box named, String text) {
  final box = input.labelled(named) ?? named;
  final value = switch (box.tag) {
    'select' when !box.lists => _choice(box, text),
    'input' when box.kind == 'range' => _amount(box, text),
    'input' when _shapes.containsKey(box.kind) => _shaped(box.kind, text),
    _ => null,
  };
  if (value == null) return false;
  if (box.disabled) throw 'The field is disabled.';
  input.changed(box, {'value': value});
  return true;
}

void aim(CssInput input, Box named) {
  if (input.labelled(named) case final field?) {
    input.focusOf(field).requestFocus();
  }
}

String _choice(Box box, String text) {
  final offered = optionsOf(box).where((it) => !it.heading && !it.off);
  final wanted = text.trim().toLowerCase();
  final found = offered.where((it) => it.label.toLowerCase() == wanted);
  return found.firstOrNull?.value ??
      (throw 'No choice is called “$text”. It offers '
          '${offered.map((it) => '“${it.label}”').join(', ')}.');
}

String _amount(Box box, String text) {
  final value = double.tryParse(text.trim());
  final (least, most) = (
    number(box.props['min']),
    number(box.props['max'], 100),
  );
  if (value == null || value < least || value > most) {
    throw '“$text” is no number from $least to $most.';
  }
  return text.trim();
}

String _shaped(String kind, String text) {
  final (shape, example) = _shapes[kind]!;
  if (RegExp('^$shape\$').hasMatch(text)) return text;
  throw 'Write a $kind as $example, not “$text”.';
}
