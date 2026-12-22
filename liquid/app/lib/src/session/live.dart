class Live<T extends Object> {
  Live(T this._handle, this.ended, {this._within});

  T? _handle;
  final String ended;
  final Live<Object>? _within;

  bool get open => _handle != null && (_within?.open ?? true);

  T get use => open ? _handle! : throw StateError(ended);

  T? close() {
    final handle = _handle;
    _handle = null;
    return handle;
  }
}

mixin HeldOpen {
  int _holds = 0;
  bool closing = false;

  void end();

  void close() {
    closing = true;
    _endWhenFree();
  }

  void Function() hold() {
    _holds++;
    var held = true;
    return () {
      if (!held) return;
      held = false;
      _holds--;
      _endWhenFree();
    };
  }

  void _endWhenFree() {
    if (closing && _holds == 0) end();
  }
}
