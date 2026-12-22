typedef TextChange = ({int start, String removed, String inserted});

typedef LineSplice = ({int line, int removed, int added});

class Lines {
  Lines(String text, {this.prose = false})
    : _text = text,
      _starts = [0, ..._startsIn(text, 0)];

  static final _breaks = RegExp('[\r\x0b\x0c\x85\u2028\u2029]');

  final bool prose;
  String _text;
  final List<int> _starts;
  int? _longest;

  String get text => _text;
  int get count => _starts.length;

  int get longest => _longest ??= [
    for (var line = 0; line < count; line++) endOf(line) - _starts[line],
  ].reduce((a, b) => a > b ? a : b);

  static Iterable<int> _startsIn(String text, int from) sync* {
    for (
      var at = text.indexOf('\n');
      at >= 0;
      at = text.indexOf('\n', at + 1)
    ) {
      yield from + at + 1;
    }
  }

  int startOf(int line) => _starts[line];

  int endOf(int line) =>
      line + 1 < count ? _starts[line + 1] - 1 : _text.length;

  int lineAt(int offset) {
    var low = 0;
    var high = count - 1;
    while (low < high) {
      final middle = (low + high + 1) >> 1;
      _starts[middle] <= offset ? low = middle : high = middle - 1;
    }
    return low;
  }

  static String drawn(String text) =>
      text.contains(_breaks) ? text.replaceAll(_breaks, ' ') : text;

  String shown(int line) => prose ? raw(line) : drawn(raw(line));

  String raw(int line) {
    final start = _starts[line];
    var end = endOf(line);
    if (end > start && line + 1 < count && _text.codeUnitAt(end - 1) == 0x0D) {
      end--;
    }
    return _text.substring(start, end);
  }

  LineSplice change(String text, TextChange change) {
    final (:start, :removed, :inserted) = change;
    final line = lineAt(start);
    final last = removed.contains('\n') ? lineAt(start + removed.length) : line;
    final added = [..._startsIn(inserted, start)];
    _starts.replaceRange(line + 1, last + 1, added);
    final by = inserted.length - removed.length;
    for (var next = line + 1 + added.length; next < _starts.length; next++) {
      _starts[next] += by;
    }
    _text = text;
    _longest = null;
    return (line: line, removed: last - line, added: added.length);
  }
}
