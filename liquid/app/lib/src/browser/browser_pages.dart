import 'browser_engine.dart';
import 'browser_history.dart';

const browserLivePages = 8;
const browserHistoryProjects = 20;

class BrowserPages {
  BrowserPages(this._create);

  final BrowserEngineFactory _create;
  final _live = <String?, BrowserPage>{};
  final _parked = <String?, BrowserMemo>{};
  final _histories = <String, BrowserHistory>{};

  BrowserHistory historyOf(String project) {
    final history = _histories.remove(project) ?? BrowserHistory();
    _histories[project] = history;
    while (_histories.length > browserHistoryProjects) {
      _histories.remove(_histories.keys.first);
    }
    return history;
  }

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

  void move(String? from, String to) {
    final page = _live.remove(from);
    final memo = _parked.remove(from);
    if (page != null) _live[to] = page;
    if (memo != null) _parked[to] = memo;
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
    _histories.clear();
  }

  BrowserPage _revive(String? thread) {
    final page = BrowserPage(_create);
    final memo = _parked.remove(thread);
    if (memo != null) page.restore(memo);
    return page;
  }
}
