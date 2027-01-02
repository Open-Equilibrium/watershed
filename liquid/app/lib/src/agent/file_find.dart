import 'package:flutter/widgets.dart';

import '../after_build.dart';
import '../workspace/document_find.dart';

typedef FileMatch = ({int text, TextRange range});

int lowerBound(int length, bool Function(int at) before) {
  var from = 0, to = length;
  while (from < to) {
    final middle = (from + to) ~/ 2;
    before(middle) ? from = middle + 1 : to = middle;
  }
  return from;
}

class FileFind() extends ChangeNotifier {
  final _field = TextEditingController();
  final _focus = FocusNode(debugLabel: 'find in file');
  var shown = false;
  var steps = 0;
  RegExp? pattern;
  List<String> _texts = const [];
  var _matches = const <FileMatch>[];
  var _at = 0;

  int? get active => _matches.isEmpty ? null : _at;

  bool get hasText => _texts.isNotEmpty;

  FileMatch? get match => _matches.isEmpty ? null : _matches[_at];

  ({List<TextRange> ranges, int active}) inText(int text) {
    final ranges = <TextRange>[];
    var active = -1;
    final first = lowerBound(_matches.length, (at) => _matches[at].text < text);
    for (
      var index = first;
      index < _matches.length && _matches[index].text == text;
      index++
    ) {
      if (index == _at) active = ranges.length;
      ranges.add(_matches[index].range);
    }
    return (ranges: ranges, active: active);
  }

  String get _label => switch (pattern) {
    null => '',
    _ when _matches.isEmpty => '0/0',
    _ => '${_at + 1}/${_matches.length}',
  };

  void open({String? query}) {
    if (query != null) {
      _field.text = query;
      _search(query);
    }
    if (!shown) protectSearchOrigin();
    shown = true;
    _field.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _field.text.length,
    );
    _focus.requestFocus();
    notifyListeners();
  }

  void close() {
    if (!shown) return;
    shown = false;
    _field.clear();
    pattern = null;
    _matches = const [];
    notifyListeners();
  }

  void clear() => read(const []);

  void replaceFirst(String text) {
    if (hasText && _texts.first != text) read([text, ..._texts.skip(1)]);
  }

  bool read(List<String> texts, {bool Function(FileMatch)? prefer}) {
    _texts = texts;
    if (pattern == null) return true;
    final matches = _find();
    if (prefer != null) {
      final hit = matches.indexed.where((pair) => prefer(pair.$2)).singleOrNull;
      if (hit == null) return false;
      _at = hit.$1;
    }
    _matches = matches;
    _at = _at.clamp(0, _matches.isEmpty ? 0 : _matches.length - 1);
    notifyListeners();
    return true;
  }

  void _search(String query) {
    pattern = query.isEmpty
        ? null
        : RegExp(RegExp.escape(query), caseSensitive: false, unicode: true);
    _matches = _find();
    _at = 0;
    steps++;
    notifyListeners();
  }

  void _step(int by) {
    if (_matches.isEmpty) return;
    _at = (_at + by) % _matches.length;
    steps++;
    notifyListeners();
  }

  List<FileMatch> _find() => [
    if (pattern case final pattern?)
      for (final (index, text) in _texts.indexed)
        for (final match in pattern.allMatches(text))
          (text: index, range: TextRange(start: match.start, end: match.end)),
  ];

  @override
  void dispose() {
    _field.dispose();
    _focus.dispose();
    super.dispose();
  }
}

class const FileFindBar({
  super.key,
  required final FileFind find,
  final String hint = 'Find in file',
  required final VoidCallback onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: find,
    builder: (context, _) => DocumentFind(
      hint: hint,
      closeTooltip: 'Close find',
      controller: find._field,
      focusNode: find._focus,
      autofocus: true,
      matches: find.pattern == null ? 0 : find._matches.length,
      label: find._label,
      onQuery: find._search,
      onStep: find._step,
      onClose: onClose,
    ),
  );
}
