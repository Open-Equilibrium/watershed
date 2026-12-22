import 'browser_defaults.dart';
import 'browser_engine.dart';
import 'browser_history.dart';

const browserLivePages = 8;

class BrowserPages {
  BrowserPages(this._create, {BrowserHistories? histories, this._defaults})
    : _histories = histories ?? BrowserHistories();

  final BrowserEngineFactory _create;
  final BrowserDefaults Function()? _defaults;
  final _live = <String?, BrowserPage>{};
  final _parked = <String?, BrowserMemo>{};
  final BrowserHistories _histories;

  BrowserHistory historyOf(String project) => _histories.of(project);

  BrowserPage pageOf(String? thread) {
    final page = _live.remove(thread) ?? _revive(thread);
    _live[thread] = page;
    while (_live.length > browserLivePages) {
      final oldest = _live.keys.first;
      final evicted = _live.remove(oldest)!;
      _parked[oldest] = evicted.memo;
      evicted.dispose();
    }
    return page;
  }

  void discard(String thread) {
    _live.remove(thread)?.dispose();
    _parked.remove(thread);
  }

  void disposeAll() {
    for (final page in _live.values) {
      page.dispose();
    }
    _live.clear();
    _parked.clear();
  }

  BrowserPage _revive(String? thread) {
    final memo = _parked.remove(thread);
    final defaults = _defaults?.call() ?? const BrowserDefaults();
    final page = BrowserPage(
      _create,
      zoom: defaults.zoom,
      viewport: defaults.viewport,
    );
    if (memo != null) page.restore(memo);
    return page;
  }
}
