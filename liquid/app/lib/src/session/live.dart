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
