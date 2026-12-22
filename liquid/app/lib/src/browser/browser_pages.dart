import 'package:flutter/foundation.dart';

import 'browser_defaults.dart';
import 'browser_engine.dart';
import 'browser_history.dart';

const browserLivePages = 8;

class BrowserPages extends ChangeNotifier {
  BrowserPages(
    this._create, {
    BrowserHistories? histories,
    this._defaults,
    this._onRequest,
  }) : _histories = histories ?? BrowserHistories();

  final BrowserEngineFactory _create;
  final BrowserDefaults Function()? _defaults;
  final void Function(String page, BrowserRequest request)? _onRequest;
  final _titles = <String, String>{};
  final _audible = <String>{};
  final _live = <String, BrowserPage>{};
  final _memos = <String, BrowserMemo>{};
  final BrowserHistories _histories;

  BrowserHistory historyOf(String project) => _histories.of(project);

  BrowserPage pageOf(String thread) {
    final page = _live.remove(thread) ?? _revive(thread);
    _live[thread] = page;
    while (_live.length > browserLivePages) {
      final oldest = _live.keys.first;
      final evicted = _live.remove(oldest)!;
      _memos[oldest] = evicted.memo;
      _audible.remove(oldest);
      evicted.dispose();
    }
    return page;
  }

  BrowserMemo? memoOf(String page) => _memos[page];

  void park(String page, BrowserMemo memo) {
    _memos[page] = memo;
    _titles[page] = _titleOf(null, memo.url);
  }

  bool audible(String page) => _audible.contains(page);

  bool muted(String page) => _memos[page]?.muted ?? false;

  String titleOf(String page) => _titles[page] ?? 'Browser';

  static String _titleOf(String? title, Uri? url) =>
      title != null && title.isNotEmpty
      ? title
      : url == null || url.authority.isEmpty
      ? 'Browser'
      : url.authority;

  void discard(String thread) {
    _live.remove(thread)?.dispose();
    _memos.remove(thread);
    _titles.remove(thread);
    _audible.remove(thread);
  }

  @override
  void dispose() {
    for (final page in _live.values) {
      page.dispose();
    }
    _live.clear();
    _memos.clear();
    super.dispose();
  }

  BrowserPage _revive(String thread) {
    final memo = _memos[thread];
    final defaults = _defaults?.call() ?? const BrowserDefaults();
    final page = BrowserPage(
      _create,
      zoom: defaults.zoom,
      viewport: defaults.viewport,
      appearance: defaults.appearance,
    );
    if (memo != null) page.restore(memo);
    page.requests.listen((request) => _onRequest?.call(thread, request));
    page.addListener(() {
      final title = _titleOf(page.status.title, page.status.url);
      final memo = page.memo;
      if (_titles[thread] == title &&
          _memos[thread] == memo &&
          _audible.contains(thread) == page.audible) {
        return;
      }
      _titles[thread] = title;
      _memos[thread] = memo;
      page.audible ? _audible.add(thread) : _audible.remove(thread);
      notifyListeners();
    });
    return page;
  }
}
