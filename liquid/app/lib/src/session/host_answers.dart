import 'backend.dart';

class HostAnswers<T extends Object>(
  final HostBackend? Function(String? address) _hostAt,
) {
  final _newest = <String?, ({int asked, HostBackend host, T told})>{};
  int _asked = 0;

  Future<bool> ask(
    String? address,
    Future<T?> Function(HostBackend host) read,
  ) async {
    final host = _hostAt(address);
    if (host == null) return false;
    final asked = ++_asked;
    final told = await read(host);
    if (told == null ||
        !identical(_hostAt(address), host) ||
        asked < (_newest[address]?.asked ?? 0)) {
      return false;
    }
    _newest[address] = (asked: asked, host: host, told: told);
    return true;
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
