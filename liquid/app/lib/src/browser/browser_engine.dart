import 'package:flutter/widgets.dart';

class BrowserStatus {
  const BrowserStatus({
    this.url,
    this.loading = false,
    this.canGoBack = false,
    this.canGoForward = false,
  });

  final Uri? url;
  final bool loading;
  final bool canGoBack;
  final bool canGoForward;
}

typedef BrowserReport = void Function(BrowserStatus status);

typedef BrowserEngineFactory = BrowserEngine Function(BrowserReport report);

abstract interface class BrowserEngine {
  Widget get view;

  Future<void> load(Uri url);

  Future<void> reload();

  Future<void> stop();

  Future<void> back();

  Future<void> forward();

  void dispose();
}

class BrowserPage extends ChangeNotifier {
  BrowserPage(BrowserEngineFactory create) {
    _engine = create(_report);
  }

  late final BrowserEngine _engine;
  BrowserStatus _status = const BrowserStatus();
  var _disposed = false;

  BrowserStatus get status => _status;

  Widget get view => _engine.view;

  Future<void> load(Uri url) {
    _report(
      BrowserStatus(
        url: url,
        loading: true,
        canGoBack: _status.canGoBack,
        canGoForward: _status.canGoForward,
      ),
    );
    return _engine.load(url);
  }

  Future<void> reload() => _engine.reload();

  Future<void> stop() => _engine.stop();

  Future<void> back() => _engine.back();

  Future<void> forward() => _engine.forward();

  void _report(BrowserStatus status) {
    if (_disposed) return;
    _status = status;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _engine.dispose();
    super.dispose();
  }
}
