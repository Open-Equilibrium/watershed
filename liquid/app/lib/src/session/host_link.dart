import 'backend.dart';

/// A way to reach another agent host through a linked host, verified by its T3 environment.

abstract interface class HostLink {
  Future<HostBackend> get backend;

  void drop();
}

class OwnConnection implements HostLink {
  OwnConnection(this._open, this.address);

  final HostOpener _open;
  final String? address;
  HostBackend? _live;

  @override
  Future<HostBackend> get backend async => _live ??= await _open(address);

  @override
  void drop() {
    _live?.close();
    _live = null;
  }
}

class VerifiedLink implements HostLink {
  VerifiedLink(this._link, this._environment);

  final HostLink _link;
  final String _environment;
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

class UnreachableLink implements HostLink {
  UnreachableLink(this._environment);

  final String _environment;

  @override
  Future<HostBackend> get backend async =>
      throw StateError('No connected host has the environment $_environment.');

  @override
  void drop() {}
}
