import 'dart:ui';

import 'css_box.dart';
import 'css_limits.dart';
import 'css_svg_shape.dart';

typedef SvgPart = ({
  String text,
  Box owner,
  Box? path,
  double? x,
  double? y,
  double dx,
  double dy,
});

final class SvgWords {
  SvgWords(this.box, this.view) {
    _visit(box, null);
    if (_text.isNotEmpty && _text.last == ' ' && !_keeps(_owners.last)) {
      _text.removeLast();
      _owners.removeLast();
      _paths.removeLast();
    }
  }

  final Box box;
  final Size view;
  final _text = <String>[];
  final _owners = <Box>[];
  final _paths = <Box?>[];
  final _places = <String, Map<int, double>>{
    for (final name in const ['x', 'y', 'dx', 'dy']) name: {},
  };

  late final String text = _text.join();

  bool _keeps(Box owner) => owner.style.preserves(0x20);

  void _visit(Box owner, Box? path) {
    final from = _text.length;
    for (final child in owner.children) {
      if (child.tag == '#text') {
        _write('${child.props['text']}', owner, path);
      } else if (const {'tspan', 'textPath'}.contains(child.tag) &&
          child.style.display != 'none') {
        _visit(child, child.tag == 'textPath' ? child : path);
      }
    }
    _place(owner, from, _text.length);
  }

  void _place(Box span, int from, int to) {
    for (final MapEntry(key: name, value: places) in _placesOf(span).entries) {
      for (final (index, place) in places.indexed) {
        if (from + index < to) {
          _places[name]!.putIfAbsent(from + index, () => place);
        }
      }
    }
  }

  void _write(String raw, Box owner, Box? path) {
    final keeps = _keeps(owner);
    for (final rune in owner.style.cased(raw).runes) {
      final space =
          rune == 0x20 || rune == 0x0a || rune == 0x09 || rune == 0x0d;
      if (space && !keeps && (_text.isEmpty || _text.last == ' ')) continue;
      _text.add(space ? ' ' : String.fromCharCode(rune));
      _owners.add(owner);
      _paths.add(path);
    }
  }

  Map<String, List<double>> _placesOf(Box span) => {
    for (final (name, basis) in [
      ('x', view.width),
      ('y', view.height),
      ('dx', view.width),
      ('dy', view.height),
    ])
      name: [
        for (final part
            in '${span.props[name] ?? ''}'
                .trim()
                .split(RegExp(r'[\s,]+'))
                .take(maxSvgPlaces))
          if (part.isNotEmpty) lengthOf(part, basis, span.style.fontSize),
      ],
  };

  late final List<List<SvgPart>> groups = () {
    final made = <List<SvgPart>>[];
    var from = 0;
    bool cut(int index) =>
        !identical(_owners[index], _owners[index - 1]) ||
        !identical(_paths[index], _paths[index - 1]) ||
        _places.values.any((places) => places.containsKey(index));
    for (var index = 1; index <= _text.length; index++) {
      if (index < _text.length && !cut(index)) continue;
      final part = (
        text: _text.sublist(from, index).join(),
        owner: _owners[from],
        path: _paths[from],
        x: _places['x']![from],
        y: _places['y']![from],
        dx: _places['dx']![from] ?? 0,
        dy: _places['dy']![from] ?? 0,
      );
      if (made.isEmpty || !identical(made.last.first.path, part.path)) {
        made.add([]);
      }
      made.last.add(part);
      from = index;
    }
    return made;
  }();
}
