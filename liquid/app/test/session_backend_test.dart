import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/session/backend.dart';

class _Session implements AgentSession {
  final _tabs = StreamController<List<BridgeServerBrowserTab>>();
  var stops = 0;
  var _disposed = false;

  Stream<T> _open<T>() => StreamController<T>().stream;

  Future<void> _stop() async {
    if (_disposed) {
      throw StateError('Try to use RustArc after it has been disposed');
    }
    stops++;
  }

  @override
  Future<String> id() async => 'thread-1';

  @override
  Stream<List<BridgeServerBrowserTab>> browserTabsEvents() => _tabs.stream;

  @override
  Future<void> browserTabsStop() => _stop();

  @override
  Stream<BridgeEvent> events({required int id}) => _open();

  @override
  Future<void> eventsStop() => _stop();

  @override
  Stream<List<BridgeLocalServer>> serversEvents() => _open();

  @override
  Future<void> serversStop() => _stop();

  @override
  Stream<List<BridgeAutomation>> automationsEvents() => _open();

  @override
  Future<void> automationsStop() => _stop();

  @override
  Stream<BridgeLineage> lineageEvents() => _open();

  @override
  Future<void> lineageStop() => _stop();

  @override
  Stream<BridgeTerminalEvent> terminalEvents({
    required String terminal,
    required int cols,
    required int rows,
  }) => _open();

  @override
  Future<void> terminalStop({required String terminal}) => _stop();

  @override
  Stream<BridgeBrowserViewItem> browserView({
    required String connection,
    required String tab,
    required int width,
    required int height,
  }) => _open();

  @override
  Future<void> browserViewStop({required String connection}) => _stop();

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

  test('cancelling any session stream after its session was closed does not '
      'stop the disposed session', () async {
    final session = _Session();
    final backend = await RustSessionBackend.of(session);
    final subscriptions = [
      backend.events(1).listen((_) {}),
      backend.serverChanges().listen((_) {}),
      backend.browserTabChanges().listen((_) {}),
      backend.automationChanges().listen((_) {}),
      backend.lineageChanges().listen((_) {}),
      backend.terminalEvents('terminal', cols: 80, rows: 24).listen((_) {}),
      backend
          .browserView('connection', 'tab', width: 1, height: 1)
          .listen((_) {}),
    ];
    backend.close();
    await Future.wait([
      for (final subscription in subscriptions) subscription.cancel(),
    ]);
    expect(session.stops, 0);
  });
}
