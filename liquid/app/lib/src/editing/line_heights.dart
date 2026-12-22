class LineHeights {
  LineHeights(int count) {
    reset(count);
  }

  var _count = 0;
  var _known = <double>[];
  final _tops = <double>[0];
  double Function(int line) _guess = _none;

  static double _none(int line) => 0;

  int get count => _count;
  var resets = 0;

  void reset(int count, [double Function(int line)? guess]) {
    resets++;
    _count = count;
    if (guess != null) _guess = guess;
    _known = List.filled(count, -1, growable: true);
    _tops.length = 1;
  }

  void splice(int line, int removed, int added) {
    _count += added - removed;
    _known.replaceRange(line + 1, line + 1 + removed, List.filled(added, -1.0));
    _forget(line);
  }

  void _forget(int line) {
    if (_tops.length > line + 1) _tops.length = line + 1;
  }

  bool measured(int line) => _known[line] >= 0;

  bool measure(int line, double height) {
    if (_known[line] == height) return false;
    _known[line] = height;
    if (_tops.length <= line + 1) return false;
    if (_tops[line + 1] == _tops[line] + height) return false;
    _forget(line);
    return true;
  }

  double height(int line) => measured(line) ? _known[line] : _guess(line);

  double top(int line) {
    for (var at = _tops.length; at <= line; at++) {
      _tops.add(_tops[at - 1] + height(at - 1));
    }
    return _tops[line];
  }

  double get total => top(_count);

  int at(double y) {
    top(_count);
    var low = 0;
    var high = _count - 1;
    while (low < high) {
      final middle = (low + high + 1) >> 1;
      _tops[middle] <= y ? low = middle : high = middle - 1;
    }
    return low;
  }
}
