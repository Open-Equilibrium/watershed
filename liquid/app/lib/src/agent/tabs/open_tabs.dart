import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart' show PageStorageBucket;

import '../../session/backend.dart';
import '../../session/session_state.dart';
import '../../under_key.dart';
import '../../workspace/workspace_state.dart';
import 'kept_scroll.dart';
import 'tab_label.dart';
import 'tab_place.dart';

class OpenTab(
  var TabPlace place, {
  var TabLabel label = .none,
  var bool seen = false,
}) {
  factory OpenTab.kept(TabPlace place, Map<String, Object?> kept) =>
      OpenTab(place, label: .kept(place, kept), seen: true)
        ..scroll = switch (kept['scroll']) {
          final num pixels => ScrollPlace(pixels.toDouble()),
          _ => null,
        };

  final storage = PageStorageBucket();
  ScrollPlace? scroll;
  List<OpenTab> back = [];
  List<OpenTab> forward = [];

  Map<String, Object?> get kept => {
    ...place.kept,
    ...label.kept,
    if (place is PagePlace) 'scroll': ?scroll?.pixels,
  };
}

typedef TabVisits = Map<String, (List<OpenTab>, List<OpenTab>)>;

class OpenTabs({
  final SessionState? session,
  final WorkspaceState? workspace,
  final TabVisits? visits,
}) extends ChangeNotifier {
  this {
    _restore();
    workspace?.rowPages.hide(workspace!.keptTabs);
    _listen(workspace?.open);
    _listen(workspace?.areas);
    _listen(workspace?.tables);
    _listen(workspace?.rowPages);
    _listen(workspace?.apps);
    _listen(session?.open);
    _listen(session?.current);
    _listen(session?.recent);
    _listen(session?.hostProblems);
    _listen(session?.agents.list);
    _listen(session?.agents.composing);
    _moves = session?.threadMoves.listen(_threadMoved);
    session?.leaving = _threadLeaving;
    workspace?.openAside = aside;
    workspace?.closeOpen = _closeShown;
    _follow();
    _label();
    _touch();
  }

  static const _reopenable = 20;
  static const _remembered = 50;

  final _tabs = <OpenTab>[];
  final _closed = <(OpenTab, int)>[];
  final _listened = <Listenable>{};
  StreamSubscription<ThreadMove>? _moves;
  ThreadSession? _live;
  var _at = 0;
  var _waiting = false;
  var _settling = false;
  var _arrived = false;
  var _aside = false;
  var _confirming = false;
  var _disposed = false;
  var _shown = const <Object?>[];

  VoidCallback? onLeave;

  List<OpenTab> get all => .unmodifiable(_tabs);

  OpenTab get selected => _tabs[_at];

  bool get waiting => _waiting;

  bool get showsThread => selected.place is ThreadPlace && !_waiting;

  bool get canReopen => _closed.isNotEmpty;

  bool canGo(int by) => _visited(by).any((visited) => !_gone(visited));

  List<OpenTab> _visited(int by) => by < 0 ? selected.back : selected.forward;

  bool _unsaved(TabPlace place) => switch (place) {
    PagePlace(:final open) => workspace?.unsaved.holds(open.page) ?? false,
    _ => false,
  };

  bool _gone(OpenTab tab) => tab.seen && _present(tab.place) == false;

  void _restore() {
    final kept = workspace?.keptTabs;
    final open = workspace?.open.value;
    if (kept != null && open == null) {
      final ids = <String>{};
      for (final (at, tab) in kept.tabs.indexed) {
        if (at == kept.selected) _at = _tabs.length;
        final place = TabPlace.of(tab);
        if (place != null && ids.add(place.id)) {
          final restored = OpenTab.kept(place, tab);
          if (visits?[place.id] case (final back, final forward)) {
            restored.back = back;
            restored.forward = forward;
          }
          _tabs.add(restored);
        }
      }
    }
    if (_tabs.isEmpty) {
      _at = 0;
      _tabs.add(OpenTab(_place() ?? const NewPlace()));
      return;
    }
    if (_at >= _tabs.length) _at = _tabs.length - 1;
    if (selected.place case final PagePlace page) {
      workspace!.open.value = page.open;
    } else if (selected.place is ThreadPlace) {
      _waiting = true;
      _touch();
    }
  }

  TabPlace? _place() {
    if (workspace?.open.value case final open?) return PagePlace(open);
    return switch (session) {
      final session? => ThreadPlace.shown(session),
      null => null,
    };
  }

  void _listen(Listenable? listenable) {
    if (listenable == null || !_listened.add(listenable)) return;
    listenable.addListener(_touch);
  }

  void _drop(Listenable? listenable) {
    if (_listened.remove(listenable)) listenable!.removeListener(_touch);
  }

  void _follow() {
    if (workspace case final workspace?) {
      for (final area in workspace.areas.value) {
        _listen(workspace.pages(area.id));
        _listen(workspace.sources(area.id));
      }
    }
    final live = session?.thread;
    if (identical(live, _live)) return;
    for (final old in _ofThread(_live)) {
      _drop(old);
    }
    _live = live;
    _ofThread(live).forEach(_listen);
  }

  static List<Listenable> _ofThread(ThreadSession? thread) => [
    if (thread != null) ...[
      thread.sessionTitle,
      thread.sessionBuiltIn,
      thread.starting,
    ],
  ];

  void _touch() {
    if (_settling || _disposed) return;
    _settling = true;
    scheduleMicrotask(_settle);
  }

  void _settle() {
    if (!_settling || _disposed) return;
    _settling = false;
    _follow();
    _navigate();
    if (selected.place case final ThreadPlace place when _waiting) {
      _waiting = !_openThread(place);
    }
    _retire();
    _label();
    workspace?.webEmbeds.keep({
      for (final tab in _tabs)
        for (final visited in [tab, ...tab.back, ...tab.forward])
          if (visited.place case PagePlace(:final open) when !_gone(visited))
            open.page,
    });
    final shown = [
      _waiting,
      canGo(-1),
      canGo(1),
      selected,
      for (final tab in _tabs) ...[
        tab,
        tab.place.id,
        tab.label,
        _unsaved(tab.place),
      ],
    ];
    if (listEquals(shown, _shown)) return;
    _shown = shown;
    save();
    notifyListeners();
  }

  void save() {
    unawaited(
      workspace?.track(
        workspace!.keptTabs.save([
          for (final tab in _tabs)
            _unsaved(tab.place) ? const NewPlace().kept : tab.kept,
        ], _at),
      ),
    );
  }

  void _navigate() {
    final arrived = _arrived;
    final aside = _aside;
    _arrived = false;
    _aside = false;
    final left = selected;
    final holds = _waiting || left.place is NewPlace;
    if (holds && workspace?.open.value == null && !arrived) return;
    final place = _place() ?? const NewPlace();
    _waiting = false;
    if (place.id == left.place.id) {
      left.place = place;
      return;
    }
    final at = _tabs.indexWhere((tab) => tab.place.id == place.id);
    final passing = switch (left.place) {
      NewPlace() || ThreadPlace(key: null) => true,
      final place => _unsaved(place),
    };
    if (at >= 0) {
      onLeave?.call();
      _tabs[at].place = place;
      if (place case PagePlace(:final open) when open.reveals) {
        _tabs[at].scroll = null;
      }
      _at = at;
      if (passing) _remove(left);
    } else if (aside && !passing) {
      onLeave?.call();
      _tabs.insert(++_at, OpenTab(place));
    } else {
      final next = OpenTab(place)..back = left.back;
      if (!passing) {
        onLeave?.call();
        _remember(next.back, left);
      }
      _tabs[_at] = next;
    }
  }

  void _remember(List<OpenTab> visited, OpenTab left) {
    left
      ..back = []
      ..forward = [];
    visited.add(left);
    if (visited.length > _remembered) visited.removeAt(0);
  }

  void go(int by) async {
    _flush();
    final left = selected;
    final visited = _visited(by);
    if (visited.isEmpty) return _touch();
    final next = visited.last;
    final readable = switch (next.place) {
      final PagePlace page when workspace != null =>
        await workspace!.keptTabs.readable(page.kept),
      _ => true,
    };
    underKey(
      (left, next),
      now: () {
        _flush();
        return _disposed ? null : (selected, _visited(by).lastOrNull);
      },
      write: () {
        visited.removeLast();
        if (!readable || _gone(next)) return go(by);
        final open = _tabs
            .where((tab) => tab.place.id == next.place.id)
            .firstOrNull;
        if (open != null) {
          if (identical(open, left)) return go(by);
          return select(open);
        }
        onLeave?.call();
        next
          ..back = left.back
          ..forward = left.forward;
        if (left.place is! NewPlace && !_unsaved(left.place)) {
          _remember(by < 0 ? next.forward : next.back, left);
        }
        _tabs[_at] = next;
        return _apply();
      },
    );
  }

  void _remove(OpenTab tab) {
    final at = _tabs.indexOf(tab);
    if (at < 0) return;
    _tabs.removeAt(at);
    if (_tabs.isEmpty) _tabs.add(OpenTab(const NewPlace()));
    if (at < _at) {
      _at--;
    } else if (at == _at) {
      if (_at >= _tabs.length) _at = _tabs.length - 1;
      _apply();
    }
  }

  void _apply() {
    final open = workspace?.open;
    _waiting = false;
    switch (selected.place) {
      case NewPlace():
        open?.value = null;
      case final PagePlace page:
        open?.value = _unsaved(page) ? page.open : page.again.open;
      case final ThreadPlace thread:
        open?.value = null;
        _waiting = !_openThread(thread);
    }
    _touch();
  }

  bool _openThread(ThreadPlace place) {
    final session = this.session;
    if (session == null) return false;
    if (place.agent) {
      session.agents.compose();
      return true;
    }
    final key = place.key;
    if (key == null) {
      session.newSession(builtIn: place.tide);
      return true;
    }
    final live = session.thread;
    if (live.key == key &&
        !live.openFailed.value &&
        !session.agents.composing.value) {
      return true;
    }
    if (session.showDraft(key)) return true;
    final listed = _listed(place);
    if (listed == null) return false;
    unawaited(session.openListed(listed, inMain: true));
    return true;
  }

  HostThread? _listed(ThreadPlace place) => switch (_hostOf(place)) {
    final host? => session!.listedThread(place.key!.thread, host),
    null => null,
  };

  HostBackend? _hostOf(ThreadPlace place) => switch (place.key?.environment) {
    final environment? => session?.hostIn(environment)?.host,
    null => null,
  };

  bool? _present(TabPlace place) {
    final workspace = this.workspace;
    bool? among(Iterable<String> ids, String area, String id) {
      if (ids.contains(id)) return true;
      return workspace!.areaRead(area) ? false : null;
    }

    switch (place) {
      case NewPlace():
        return null;
      case ThreadPlace(draft: true) || ThreadPlace(key: null):
        return null;
      case final ThreadPlace place:
        if (_listed(place) != null) return true;
        return _hostOf(place) == null ? null : false;
      case PagePlace(:final open) when workspace != null:
        if (open.table case final table?) {
          if (workspace.pageWork(table) != null) return null;
          if (!workspace.tablesRead) return null;
          return workspace.tables.value.any((known) => known.id == table);
        }
        if (open.app case final app?) {
          if (!workspace.appsRead) return null;
          return workspace.apps.value.any((known) => known.id == app);
        }
        if (open.source case final source?) {
          final sources = workspace.sources(open.area);
          return among(sources.value.map((it) => it.id), open.area, source);
        }
        if (open.rowOf case final table?) {
          if (workspace.rowPages[open.page] != null) return true;
          if (workspace.rowPages.gone(open.page)) return false;
          if (!workspace.tablesRead) return null;
          return workspace.tables.value.any((known) => known.id == table)
              ? null
              : false;
        }
        if (_unsaved(place) || workspace.pageWork(open.page) != null) {
          return null;
        }
        final pages = workspace.pages(open.area);
        return among(pages.value.map((it) => it.id), open.area, open.page);
      case PagePlace():
        return null;
    }
  }

  void _retire() {
    final gone = <OpenTab>[];
    var ask = false;
    for (final tab in _tabs) {
      if (tab.place case final ThreadPlace place
          when place.draft && _listed(place) != null) {
        tab.place = place.started;
      }
      final present = _present(tab.place);
      if (present ?? false) tab.seen = true;
      if (present != false || !tab.seen) continue;
      tab.place is ThreadPlace ? ask = true : gone.add(tab);
    }
    if (ask) unawaited(_confirm());
    gone.forEach(_remove);
  }

  Future<void> _confirm() async {
    if (_confirming) return;
    _confirming = true;
    final current = await session!.loadThreads();
    _confirming = false;
    if (_disposed || !current) return;
    final gone = [
      for (final tab in _tabs)
        if (tab.place is ThreadPlace &&
            tab.seen &&
            _present(tab.place) == false)
          tab,
    ];
    gone.forEach(_remove);
    _touch();
  }

  void _label() {
    workspace?.rowPages.show(this, {
      for (final tab in [..._tabs, for (final (tab, _) in _closed) tab])
        for (final visit in [tab, ...tab.back, ...tab.forward])
          if (visit.place case PagePlace(
            open: OpenPage(rowOf: _?, :final page),
          ))
            page,
    });
    for (final tab in _tabs) {
      tab.label =
          TabLabel.of(tab.place, session: session, workspace: workspace) ??
          tab.label;
    }
  }

  void _threadMoved(ThreadMove move) {
    final to = move.to;
    if (to == null) return;
    final known = [..._tabs, for (final (tab, _) in _closed) tab];
    for (final tab in [
      for (final tab in known) ...[tab, ...tab.back, ...tab.forward],
    ]) {
      if (tab.place case final ThreadPlace place when place.key == move.from) {
        tab.place = place.at(to);
      }
    }
    _touch();
  }

  void _threadLeaving(ThreadKey key) {
    final tab = _tabs.where((tab) {
      final place = tab.place;
      return place is ThreadPlace && place.key == key;
    }).firstOrNull;
    if (tab != null && _tabs.length > 1) _forget(tab);
  }

  bool _closeShown() {
    if (_tabs.length < 2) return false;
    _forget(selected);
    return true;
  }

  void _forget(OpenTab tab) {
    _flush();
    onLeave?.call();
    _remove(tab);
    _touch();
  }

  void _flush() {
    if (_settling) _settle();
  }

  void arrive() {
    _arrived = true;
    _touch();
  }

  void aside(VoidCallback open) {
    _flush();
    _aside = true;
    open();
    _touch();
  }

  void showThread() {
    _flush();
    if (_waiting) return;
    aside(() {
      workspace?.open.value = null;
      arrive();
    });
    _flush();
  }

  void select(OpenTab tab) {
    _flush();
    final at = _tabs.indexOf(tab);
    if (at < 0 || at == _at) return;
    onLeave?.call();
    _at = at;
    _apply();
  }

  void step(int by) => select(_tabs[(_at + by) % _tabs.length]);

  void openNew() => _add(OpenTab(const NewPlace()), _at + 1);

  void _add(OpenTab tab, int at) {
    _flush();
    final open = _tabs.where((it) => it.place.id == tab.place.id).firstOrNull;
    if (open != null) return select(open);
    onLeave?.call();
    if (selected.place is NewPlace) {
      _tabs[_at] = tab;
    } else {
      _at = at > _tabs.length ? _tabs.length : at;
      _tabs.insert(_at, tab);
    }
    _apply();
  }

  bool close(OpenTab tab) {
    _flush();
    final at = _tabs.indexOf(tab);
    if (at < 0) return true;
    if (tab.place is NewPlace) {
      if (_tabs.length == 1) return false;
    } else {
      if (at == _at) onLeave?.call();
      if (!_unsaved(tab.place)) _closed.add((tab, at));
      if (_closed.length > _reopenable) _closed.removeAt(0);
    }
    _remove(tab);
    _touch();
    return true;
  }

  void closeOthers(OpenTab tab) {
    select(tab);
    for (final other in all) {
      if (!identical(other, tab)) close(other);
    }
  }

  void reopen() {
    _flush();
    while (_closed.isNotEmpty) {
      final (tab, at) = _closed.removeLast();
      if (_gone(tab)) continue;
      if (_tabs.any((open) => open.place.id == tab.place.id)) continue;
      return _add(tab, at);
    }
    notifyListeners();
  }

  void move(int from, int to) {
    _flush();
    final shown = selected;
    final to_ = to.clamp(0, _tabs.length - 1);
    if (from == to_) return;
    _tabs.insert(to_, _tabs.removeAt(from));
    _at = _tabs.indexOf(shown);
    _touch();
  }

  @override
  void dispose() {
    visits
      ?..clear()
      ..addEntries([
        for (final tab in _tabs)
          if (tab.back.isNotEmpty || tab.forward.isNotEmpty)
            MapEntry(tab.place.id, (tab.back, tab.forward)),
      ]);
    workspace?.rowPages.hide(this);
    _disposed = true;
    for (final listenable in _listened) {
      listenable.removeListener(_touch);
    }
    unawaited(_moves?.cancel());
    if (session?.leaving == _threadLeaving) session?.leaving = null;
    if (workspace?.openAside == aside) workspace?.openAside = null;
    if (workspace?.closeOpen == _closeShown) workspace?.closeOpen = null;
    super.dispose();
  }
}
