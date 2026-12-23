import 'backend.dart';

abstract interface class HostLink() {
  Future<HostBackend> get backend;

  void drop();
}

class OwnConnection(final HostOpener _open, final String? address)
    implements HostLink {
  HostBackend? _live;

  @override
  Future<HostBackend> get backend async => _live ??= await _open(address);

  @override
  void drop() {
    _live?.close();
    _live = null;
  }
}

class VerifiedLink(final HostLink _link, final String _environment)
    implements HostLink {
  bool _checked = false;

  @override
  Future<HostBackend> get backend async {
    final host = await _link.backend;
    if (!_checked) {
      if (await host.environmentId() != _environment) {
        _link.drop();
        throw StateError('This host is not the one the move was made to.');
      }
      _checked = true;
    }
    return host;
  }

  @override
  void drop() {
    _checked = false;
    _link.drop();
  }
}

class UnreachableLink(final String _environment) implements HostLink {
  @override
  Future<HostBackend> get backend async =>
      throw StateError('No connected host has the environment $_environment.');

  @override
  void drop() {}
}
