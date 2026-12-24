import 'backend.dart';

class HostAnswers<T extends Object>(
  final HostBackend? Function(String? address) _hostAt,
) {
  final _newest = <String?, ({int asked, HostBackend host, T told})>{};
  int _asked = 0;

  Future<void> ask(
    String? address,
    Future<T?> Function(HostBackend host) read,
    void Function(T told) kept,
  ) async {
    final host = _hostAt(address);
    if (host == null) return;
    final asked = ++_asked;
    final told = await read(host);
    if (told == null ||
        !identical(_hostAt(address), host) ||
        asked < (_newest[address]?.asked ?? 0)) {
      return;
    }
    _newest[address] = (asked: asked, host: host, told: told);
    kept(told);
  }

  T? last(String? address) => _newest[address]?.told;

  T? now(String? address) => switch (_newest[address]) {
    (asked: _, :final host, :final told)
        when identical(_hostAt(address), host) =>
      told,
    _ => null,
  };

  void forget(String? address) => _newest.remove(address);
}
