import 'dart:ui';

import '../svg_path.dart';

Path svgPath(String data) {
  final scan = _Scan(data);
  var command = '';
  String? read() {
    if (!scan.skipSeparators()) return null;
    if (scan.atLetter) {
      command = scan.letter();
    } else if (command == 'Z' || command == 'z') {
      throw FormatException('Numbers after a close in $data');
    } else if (command == 'M' || command == 'm') {
      command = command == 'M' ? 'L' : 'l';
    }
    if (command.isEmpty || !'MLHVCSQTAZ'.contains(command.toUpperCase())) {
      throw FormatException('Unknown command "$command" in $data');
    }
    return command;
  }

  return drawPath(read, scan.number, scan.flag);
}

class _Scan(final String _data) {
  var _at = 0;

  bool skipSeparators() {
    while (_at < _data.length && ' \t\r\n,'.contains(_data[_at])) {
      _at++;
    }
    return _at < _data.length;
  }

  bool get atLetter => pathLetter(_data.codeUnitAt(_at));

  String letter() => _data[_at++];

  double number() {
    skipSeparators();
    final start = _at;
    if (_at < _data.length && '+-'.contains(_data[_at])) _at++;
    final fraction = _at < _data.length && _data[_at] == '.';
    _digits();
    if (_at < _data.length && _data[_at] == '.') {
      _at++;
      _digits();
    }
    if (_at < _data.length && 'eE'.contains(_data[_at])) {
      _at++;
      if (_at < _data.length && '+-'.contains(_data[_at])) _at++;
      _digits();
    }
    final text = _data.substring(start, _at);
    final value = double.tryParse(
      fraction ? text.replaceFirst('.', '0.') : text,
    );
    if (value == null) {
      throw FormatException('Expected a number in $_data at $start');
    }
    return value;
  }

  bool flag() {
    skipSeparators();
    final digit = _data[_at++];
    if (digit == '0') return false;
    if (digit == '1') return true;
    throw FormatException('Expected an arc flag in $_data');
  }

  void _digits() {
    while (_at < _data.length &&
        _data.codeUnitAt(_at) >= 48 &&
        _data.codeUnitAt(_at) <= 57) {
      _at++;
    }
  }
}
