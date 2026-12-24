class Reread(final Future<void> Function() _read) {
  Future<void>? _reading;
  bool _again = false;

  Future<void> call() {
    if (_reading case final reading?) {
      _again = true;
      return reading;
    }
    return _reading = _loop();
  }

  Future<void> _loop() async {
    try {
      do {
        _again = false;
        await _read();
      } while (_again);
    } finally {
      _reading = null;
    }
  }
}
