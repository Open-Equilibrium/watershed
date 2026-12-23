import '../rust/api/reader.dart';

class KeptRead<T> {
  KeptRead(this._reader, this._of);

  final BridgeReader _reader;
  final List<T> Function(BridgePart part) _of;
  var _items = <T>[];
  Future<void> _last = Future.value();

  Future<List<T>> call() {
    final read = _last.then((_) => _read());
    _last = read.then((_) {}, onError: (Object _) {});
    return read;
  }

  Future<List<T>> _read() async {
    BridgePart part;
    do {
      part = await _reader.read();
      final changed = _of(part);
      if (part.removed == 0 && changed.isEmpty) continue;
      _items = [
        ..._items.take(part.at),
        ...changed,
        ..._items.skip(part.at + part.removed),
      ];
    } while (part.more);
    return _items;
  }

  void dispose() => _reader.dispose();
}
