import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/browser.dart';
import '../session/backend.dart';
import 'browser_engine.dart' show BrowserAppearance;
import 'browser_viewport.dart';

const serverMoveFailed = 'Unable to move the browser tab';
const _popupWait = Duration(seconds: 5);
const serverCloseFailed = 'Unable to close the browser tab';

String serverTabTitle(BridgeServerBrowserTab tab) {
  if (tab.title case final title? when title.isNotEmpty) return title;
  final host = Uri.tryParse(tab.url ?? '')?.authority ?? '';
  return host.isEmpty ? 'Browser' : host;
}

const fillViewport = BridgeBrowserViewport(
  kind: BridgeBrowserViewportKind.fill,
  width: 0,
  height: 0,
);

BridgeBrowserViewport serverViewport(DeviceViewport? viewport) {
  if (viewport == null) return fillViewport;
  final preset = viewport.preset;
  return BridgeBrowserViewport(
    kind: preset == null
        ? BridgeBrowserViewportKind.freeform
        : BridgeBrowserViewportKind.preset,
    width: viewport.width,
    height: viewport.height,
    preset: preset?.id,
  );
}

DeviceViewport? deviceViewport(BridgeBrowserViewport? viewport) {
  if (viewport == null || viewport.kind == BridgeBrowserViewportKind.fill) {
    return null;
  }
  return (
    width: viewport.width,
    height: viewport.height,
    preset: devicePresets
        .where((preset) => preset.id == viewport.preset)
        .firstOrNull,
    aspectRatio: null,
  );
}

typedef ServerReveal = ({String tab, bool force, bool listed});

class ServerTabs extends ChangeNotifier {
  ServerTabs(this._session, {required this.onReveal, required this.onError});

  final SessionBackend _session;
  final ValueChanged<ServerReveal> onReveal;
  final ValueChanged<String> onError;
  final _suppressed = <String>{};
  final _opened = <BridgeServerBrowserTab>[];
  List<BridgeServerBrowserTab>? _listed;
  StreamSubscription<List<BridgeServerBrowserTab>>? _changes;
  ({String tab, VoidCallback show, Timer expiry})? _awaited;
  var _disposed = false;

  void whenListed(String id, VoidCallback show) {
    _awaited?.expiry.cancel();
    _awaited = (
      tab: id,
      show: show,
      expiry: Timer(_popupWait, () => _awaited = null),
    );
    _showAwaited();
  }

  void _showAwaited() {
    final awaited = _awaited;
    if (awaited == null || tab(awaited.tab) == null) return;
    awaited.expiry.cancel();
    _awaited = null;
    awaited.show();
  }

  List<BridgeServerBrowserTab> get tabs => [
    for (final tab in [...?_listed, ..._opened])
      if (!tab.hidden && !_suppressed.contains(tab.tab)) tab,
  ];

  BridgeServerBrowserTab? tab(String id) {
    for (final tab in tabs) {
      if (tab.tab == id) return tab;
    }
    return null;
  }

  Future<void> start() async {
    try {
      final first = await _session.browserTabs();
      if (_disposed) return;
      _listed = first;
      _changed();
      _changes = _session.browserTabChanges().listen(
        _list,
        onError: (Object error) =>
            onError('Server browser tabs stopped updating: $error'),
      );
    } on Object catch (error) {
      if (!_disposed) onError('Could not list the server browser tabs: $error');
    }
  }

  void _list(List<BridgeServerBrowserTab> next) {
    final before = {for (final tab in tabs) tab.tab: tab};
    final previous = {for (final tab in _listed ?? const []) tab.tab: tab};
    final reveals = [
      for (final tab in next)
        if (tab.reveal case final request?
            when !_suppressed.contains(tab.tab) &&
                previous[tab.tab]?.reveal != request)
          (
            tab: tab.tab,
            force: tab.revealForce,
            listed: before.containsKey(tab.tab),
          ),
    ];
    _listed = next;
    final ids = {for (final tab in next) tab.tab};
    _opened.removeWhere((tab) => ids.contains(tab.tab));
    _suppressed.removeWhere((tab) => !ids.contains(tab));
    _changed();
    reveals.forEach(onReveal);
    _showAwaited();
  }

  Future<BridgeServerBrowserTab?> open({
    String? url,
    BridgeBrowserViewport? viewport,
    BrowserAppearance? appearance,
    double? zoom,
  }) async {
    try {
      final tab = await _session.browserOpen(
        url: url,
        viewport: viewport,
        colorScheme: appearance?.name,
        zoomFactor: zoom,
      );
      if (_disposed) return null;
      if (!(_listed ?? const []).any((listed) => listed.tab == tab.tab)) {
        _opened.add(tab);
      }
      _changed();
      return tab;
    } on Object catch (error) {
      if (!_disposed) onError('Unable to open browser: $error');
      return null;
    }
  }

  Future<void> close(String tab, {String failure = serverCloseFailed}) async {
    _suppressed.add(tab);
    _changed();
    try {
      await _session.browserClose(tab);
    } on Object catch (error) {
      if (_disposed) return;
      _suppressed.remove(tab);
      _changed();
      onError('$failure: $error');
    }
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _awaited?.expiry.cancel();
    unawaited(_changes?.cancel());
    super.dispose();
  }
}
