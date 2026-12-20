import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/backend.dart';

class _Session implements AgentSession {
  final _tabs = StreamController<List<BridgeServerBrowserTab>>();
  var stops = 0;
  var _disposed = false;

  @override
  Future<String> id() async => 'thread-1';

  @override
  Stream<List<BridgeServerBrowserTab>> browserTabsEvents() => _tabs.stream;

  @override
  Future<void> browserTabsStop() async {
    if (_disposed) {
      throw StateError('Try to use RustArc after it has been disposed');
    }
    stops++;
  }

  @override
  void dispose() => _disposed = true;

  @override
  bool get isDisposed => _disposed;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  test('cancelling a browser-tabs stream stops the session stream', () async {
    final session = _Session();
    final backend = await RustSessionBackend.of(session);
    final subscription = backend.browserTabChanges().listen((_) {});
    await subscription.cancel();
    expect(session.stops, 1);
  });

  test('cancelling a browser-tabs stream after its session was closed does '
      'not stop the disposed session', () async {
    final session = _Session();
    final backend = await RustSessionBackend.of(session);
    final subscription = backend.browserTabChanges().listen((_) {});
    backend.close();
    await subscription.cancel();
    expect(session.stops, 0);
  });
}
