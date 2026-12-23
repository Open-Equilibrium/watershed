import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_address.dart';
import '../browser/browser_engine.dart';
import '../browser/browser_history.dart';
import '../browser/browser_pages.dart';
import '../browser/browser_profiles.dart';
import '../browser/server_tabs.dart';
import '../diff/diff_model.dart';
import '../diff/diff_view.dart';
import '../diff/diff_settings.dart';
import '../rust/api/conversation.dart';
import '../rust/api/details.dart';
import '../menu.dart';
import '../session/backend.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../terminal/thread_terminal.dart' show terminalLabel;
import '../terminal/thread_terminals.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cards.dart';
import '../workspace/section/section_links.dart' show Links;
import 'browser_mini_player.dart';
import 'browser_tab.dart';
import 'chat_settings.dart';
import 'files_panel.dart';
import 'git_actions.dart';
import 'linked_items.dart';
import 'linked_thread_pane.dart';
import 'panel_tabs.dart';
import 'pull_request_tab.dart';
import 'right_panel.dart';
import 'saved_panel.dart';
import 'server_browser_tab.dart';
import 'session_card_settings.dart';
import 'session_menus.dart';
import 'side_chat.dart';
import 'subagents_panel.dart';
import 'terminal_panel.dart';
import 'tabs/sliding_tabs.dart';

class _SessionTool<T> {
  _SessionTool(this._create, this._end);

  final T Function(SessionBackend session) _create;
  final void Function(T value) _end;
  SessionBackend? _session;
  T? value;

  T? of(SessionBackend? session) {
    if (!identical(session, _session)) {
      dispose();
      _session = session;
      if (session != null) value = _create(session);
    }
    return value;
  }

  void dispose() {
    if (value case final T value?) _end(value);
    value = null;
    _session = null;
  }
}

class _ThreadPanel {
  final tabs = PanelTabs();
  final files = FilesController();
  final keptTerminals = <String>{};
  SessionBackend? _asked;
  Future<Set<String>?>? _running;

  Future<Set<String>?> running(SessionBackend session) {
    if (!identical(session, _asked)) {
      _asked = session;
      _running = _list(session);
    }
    return _running!;
  }

  static Future<Set<String>?> _list(SessionBackend session) async {
    try {
      return (await session.terminals()).toSet();
    } on Object {
      return null;
    }
  }

  void dispose() {
    tabs.dispose();
    files.dispose();
  }
}

const popupLimit = 5;
const popupLimitText =
    'Pages already opened $popupLimit tabs or windows here. Close one to let '
    'them open more.';

const pageAsks = 'asks you';

class RightPanels extends ChangeNotifier implements SideChats {
  RightPanels({
    required this.state,
    required BrowserEngineFactory engine,
    required this.chatSettings,
    required this.onShowThread,
    required this.showsThread,
  }) {
    _browsers = BrowserPages(
      engine,
      histories: browserHistories,
      defaults: () => chatSettings.value.browser,
      onRequest: _pageAsked,
    );
    Links.inApp = _openLink;
    state.current.addListener(_threadChanged);
    _browsers.addListener(_pagesChanged);
    _floating.addListener(notifyListeners);
    state.panelMemory.addListener(_restorePanels);
    _moves = state.threadMoves.listen(_threadMoved);
    _downloads = BrowserDownloads.ended.listen(_downloadEnded);
    state.sideChats = this;
  }

  final SessionState state;
  final ChatSettingsController chatSettings;
  final VoidCallback onShowThread;
  final bool Function() showsThread;
  late final BrowserPages _browsers;
  final _popups = <String, String>{};
  final _threads = <ThreadKey, _ThreadPanel>{};
  final _openers = <String, String>{};
  var _pagesMade = 0;
  var _keeping = false;
  var _disposed = false;
  late final StreamSubscription<ThreadMove> _moves;
  late final StreamSubscription<BrowserDownloadEnd> _downloads;

  final focus = FocusNode(debugLabel: 'right panel');
  final contentFocus = FocusNode(debugLabel: 'file contents');
  final sideComposer = FocusNode(debugLabel: 'side chat composer');
  final _sides = <ThreadKey, SideChat>{};
  final _read = <String, LinkedThread>{};
  String? _sideAwaitsFocus;
  final adding = ValueNotifier(0);
  final picked = ValueNotifier(const <String>{});
  final _floating = ValueNotifier<({ThreadKey thread, String page})?>(null);
  final _floatingServer = ValueNotifier<({ThreadKey thread, String tab})?>(
    null,
  );
  late final _servers = _SessionTool(_listServerTabs, (tabs) => tabs.dispose());
  late final _shells = _SessionTool(
    (session) => ThreadTerminals(
      session,
      onError: _fail,
      onExit: closeTerminal,
      running: (id) => _keptRuns(session, id),
    ),
    (terminals) => terminals.dispose(),
  );

  void _fail(String text) => state.notify(NoticeLevel.error, text);

  void _inform(String text) => state.notify(NoticeLevel.info, text);

  _ThreadPanel get _panel => _panelOf(state.thread.key);

  _ThreadPanel _panelOf(ThreadKey key) => _threads.putIfAbsent(key, () {
    final panel = _ThreadPanel();
    _restore(key, panel);
    panel.tabs.addListener(() => _tabsChanged(panel));
    return panel;
  });

  void _restore(ThreadKey key, _ThreadPanel panel) {
    final saved = state.panelMemory.of(key);
    if (saved == null || panel.tabs.all.isNotEmpty) return;
    restorePanel(
      panel.tabs,
      saved,
      _browsers,
      chatSettings.value.browser.profiles,
      () => '${_pagesMade++}',
    );
    if (panel.tabs.active case FilePanelTab(:final path)) {
      panel.files.open(path);
    }
    panel.keptTerminals.addAll([
      for (final tab in panel.tabs.all.whereType<TerminalPanelTab>())
        ...tab.terminals,
    ]);
  }

  void _restorePanels() {
    for (final key in [..._threads.keys]) {
      if (key != state.thread.key &&
          state.panelMemory.forgot(key.environment)) {
        _drop(_threads.remove(key)!);
      }
    }
    for (final MapEntry(:key, :value) in _threads.entries) {
      _restore(key, value);
    }
    notifyListeners();
  }

  void _pagesChanged() {
    _keepPanels();
    notifyListeners();
  }

  void _keepPanels() {
    if (_keeping) return;
    _keeping = true;
    scheduleMicrotask(() {
      _keeping = false;
      if (_disposed) return;
      for (final MapEntry(:key, value: _ThreadPanel(:tabs))
          in _threads.entries) {
        state.panelMemory.keep(key, savedPanel(tabs, _browsers));
      }
    });
  }

  void meetSession() {
    serverTabs;
    final session = state.thread.session;
    if (session == null || _panel.keptTerminals.isEmpty) return;
    unawaited(_dropLost(session, _panel));
  }

  Future<void> _dropLost(SessionBackend session, _ThreadPanel panel) async {
    final running = await panel.running(session);
    if (running == null || _disposed || !identical(session, panel._asked)) {
      return;
    }
    for (final id in panel.keptTerminals.difference(running)) {
      _dropTerminal(panel, id);
    }
  }

  Future<bool>? _keptRuns(SessionBackend session, String id) {
    final panel = _panel;
    if (!panel.keptTerminals.contains(id)) return null;
    return panel
        .running(session)
        .then((running) => running?.contains(id) ?? true);
  }

  void _dropTerminal(_ThreadPanel panel, String id) {
    panel.keptTerminals.remove(id);
    if (identical(panel, _threads[state.thread.key])) _shells.value?.drop(id);
    for (final tab in panel.tabs.all.whereType<TerminalPanelTab>()) {
      if (!tab.terminals.contains(id)) continue;
      final left = tab.without(id);
      left == null ? panel.tabs.close([tab.id]) : panel.tabs.update(left);
      return;
    }
  }

  PanelTabs get tabs => _panel.tabs;

  bool get asksHidden =>
      !tabs.shown &&
      tabs.all.whereType<BrowserPanelTab>().any(
        (tab) => _browsers.asks(tab.page) && _floating.value?.page != tab.page,
      );

  FilesController get files => _panel.files;

  Future<Set<UnsavedFile>> saveEdits(Duration wait) async => {
    for (final unsaved in await Future.wait([
      for (final panel in _threads.values) panel.files.saveEdits(wait),
    ]))
      ...unsaved,
  };

  bool _fits(PanelTab tab) =>
      !tab.kind.needsGit ||
      state.thread.git.value.gitThread ||
      tab.kind == PanelKind.diff && state.thread.diffAvailable;

  List<PanelTab> get listed => [
    for (final tab in tabs.all)
      if (_fits(tab)) tab,
  ];

  PanelTab? get active {
    final active = tabs.active;
    return active == null || _fits(active) ? active : listed.lastOrNull;
  }

  ThreadTerminals? get terminals => _shells.of(state.thread.session);

  ServerTabs? get serverTabs => _servers.of(state.thread.session);

  ServerTabs _listServerTabs(SessionBackend session) {
    final servers = ServerTabs(session, onReveal: _reveal, onError: _fail)
      ..addListener(_serverTabsChanged);
    unawaited(servers.start());
    return servers;
  }

  void _tabsChanged(_ThreadPanel panel) {
    final files = panel.files;
    switch (panel.tabs.active) {
      case FilePanelTab(:final path) when files.path != path:
        files.open(path);
      case SinglePanelTab(kind: PanelKind.files) when files.path != null:
        files.browse();
      default:
    }
    if (panel.tabs.shown && identical(panel, _threads[state.thread.key])) {
      _dock(panel.tabs.active);
    }
    final ids = {for (final tab in panel.tabs.all) tab.id};
    if (!picked.value.every(ids.contains)) picked.value = const {};
    _keepPanels();
    notifyListeners();
  }

  void _threadChanged() {
    picked.value = const {};
    _dropRead(_read.keys);
    _servers.dispose();
    _shells.dispose();
    notifyListeners();
  }

  ThreadKey _besideCurrent(String thread) =>
      (environment: state.thread.key.environment, thread: thread);

  SideChat _sideOf(String thread, {required bool subagent}) {
    final key = _besideCurrent(thread);
    return _sides.putIfAbsent(key, () {
      late final SideChat side;
      return side = SideChat(
        state,
        BridgeConversationThread(
          environment: key.environment!,
          thread: thread,
          title: subagent ? newSubagent : newSideChat,
          address: state.thread.address,
        ),
        () {
          if (identical(_sides[key], side)) _sides.remove(key);
          side.close();
        },
      );
    });
  }

  LinkedThread _readOf(LinkedThreadPanelTab tab) => _read.putIfAbsent(
    tab.id,
    () => LinkedThread(
      state,
      environment: tab.environment,
      thread: tab.thread,
      label: _placeOf(tab),
    )..state.thread.sessionTitle.addListener(notifyListeners),
  );

  void _dropRead(Iterable<String> ids) {
    for (final id in [...ids]) {
      _read.remove(id)
        ?..state.thread.sessionTitle.removeListener(notifyListeners)
        ..close();
    }
  }

  BridgeSubagent? _placedAt(LinkedThreadPanelTab tab) => state
      .thread
      .lineage
      .value
      ?.subagents
      .where(
        (row) =>
            row.placeEnvironment == tab.environment &&
            row.placeThread == tab.thread,
      )
      .firstOrNull;

  String _placeOf(LinkedThreadPanelTab tab) =>
      _placedAt(tab)?.place ?? 'the linked environment';

  String _titleOf(LinkedThreadPanelTab tab) => [
    _read[tab.id]?.state.thread.sessionTitle.value,
    _placedAt(tab)?.title,
  ].nonNulls.firstWhere((title) => title.isNotEmpty, orElse: () => newSubagent);

  void Function()? _ownOf(LinkedThreadPanelTab tab) =>
      state.hostIn(tab.environment) == null
      ? null
      : () => unawaited(
          state.openSource(tab.thread, environment: tab.environment),
        );

  HostThread? _listedSide(String thread) =>
      state.listedThread(thread, state.thread.host);

  bool _sideTakesFocus(String thread) {
    if (_sideAwaitsFocus != thread) return false;
    _sideAwaitsFocus = null;
    return focus.hasFocus;
  }

  @override
  void openSideChat(ThreadKey of, String thread, {bool subagent = false}) {
    if (of == state.thread.key) onShowThread();
    _panelOf(of).tabs.open(ThreadPanelTab(thread, subagent: subagent));
    _sideAwaitsFocus = thread;
    takeFocus();
  }

  @override
  void openLinkedThread(ThreadKey of, String environment, String thread) {
    if (of == state.thread.key) onShowThread();
    _panelOf(of).tabs.open(LinkedThreadPanelTab(environment, thread));
    takeFocus();
  }

  @override
  void dropSideChat(ThreadKey of, String thread) =>
      _threads[of]?.tabs.close([ThreadPanelTab(thread).id]);

  @override
  bool holdsSideChat(ThreadKey of, String thread) =>
      _threads[of]?.tabs.of(ThreadPanelTab(thread).id) != null;

  void _closeSide(String thread) {
    final key = _besideCurrent(thread);
    if (_sides[key]?.unsent ?? false) return;
    unawaited(state.closeSideChat(key));
  }

  void _drop(_ThreadPanel panel) {
    for (final tab in panel.tabs.all.whereType<BrowserPanelTab>()) {
      _browsers.discard(tab.page);
    }
    panel.dispose();
  }

  void _threadMoved(ThreadMove move) {
    final (:from, :to) = move;
    if (to == null) {
      state.panelMemory.keep(from, null);
      for (final MapEntry(key: of, value: panel) in [..._threads.entries]) {
        if (of.environment != from.environment) continue;
        panel.tabs.close([ThreadPanelTab(from.thread).id]);
      }
    }
    if (from == state.thread.key) return;
    if (to != null && state.panelMemory.of(from) != null) _panelOf(from);
    final panel = _threads.remove(from);
    if (panel == null) return;
    if (to == null) {
      _drop(panel);
    } else {
      _threads.remove(to)?.dispose();
      _threads[to] = panel;
      if (from.environment != to.environment) {
        panel.tabs.close([
          for (final tab in panel.tabs.all)
            if (tab is ThreadPanelTab || tab is LinkedThreadPanelTab) tab.id,
        ]);
      }
      state.panelMemory.keep(from, null);
      _keepPanels();
      notifyListeners();
    }
  }

  void _serverTabsChanged() {
    final servers = _servers.value;
    if (servers == null) return;
    final front = switch (tabs.active) {
      ServerPanelTab(:final tab) => _openers[tab],
      _ => null,
    };
    tabs.listServers(servers.tabs.map((tab) => tab.tab), opener: front);
    final floating = _floatingServer.value;
    if (floating != null && servers.tab(floating.tab) == null) {
      final opener = servers.tab(_openers[floating.tab] ?? '');
      final front = tabs.shown ? tabs.active?.id : null;
      _floatingServer.value =
          opener == null || front == ServerPanelTab(opener.tab).id
          ? null
          : (thread: floating.thread, tab: opener.tab);
    }
    for (final tab in servers.tabs) {
      if (tab.opener case final opener?) _openers[tab.tab] = opener;
    }
    _openers.removeWhere((tab, _) => servers.tab(tab) == null);
    notifyListeners();
  }

  void _reveal(ServerReveal reveal) {
    if (!chatSettings.value.autoShowFloatingPreview && !reveal.force) return;
    if (reveal.listed) {
      if (reveal.force) _selectServer(reveal.tab);
      return;
    }
    _floatServer(reveal.tab);
  }

  void _selectServer(String id) {
    _open(ServerPanelTab(id));
  }

  void _floatServer(String id) {
    final thread = state.thread;
    if (thread.session == null) return;
    _floating.value = null;
    if (tabs.active?.id == ServerPanelTab(id).id) tabs.hide();
    _floatingServer.value = (thread: thread.key, tab: id);
  }

  void _showPopup(String id, {bool floating = false}) => _servers.value
      ?.whenListed(id, () => floating ? _floatServer(id) : _selectServer(id));

  void hide() {
    if (tabs.shown && chatSettings.value.autoShowFloatingPreview) {
      switch (active) {
        case BrowserPanelTab(:final page) when _floats(page):
          _floatBrowser(page);
        case ServerPanelTab(:final tab)
            when _servers.value?.tab(tab)?.url != null:
          _floatServer(tab);
        default:
      }
    }
    tabs.hide();
  }

  bool _floats(String id) {
    final page = _browsers.pageOf(id);
    final url = page.target;
    return url != null &&
        page.unloadedUrl == null &&
        !page.separate &&
        !(state.thread.address != null && browserIsLoopback(url));
  }

  void _dock(PanelTab? front) {
    switch (front) {
      case BrowserPanelTab(:final page) when _floating.value?.page == page:
        _floating.value = null;
      case ServerPanelTab(:final tab) when _floatingServer.value?.tab == tab:
        _floatingServer.value = null;
      default:
    }
  }

  void _floatBrowser(String page) {
    _floatingServer.value = null;
    final thread = state.thread;
    _floating.value = thread.session == null
        ? null
        : (thread: thread.key, page: page);
    tabs.hide();
  }

  Future<void> _moveToServer(String id) async {
    final servers = serverTabs;
    final from = tabs;
    final page = _browsers.pageOf(id);
    final url = page.target;
    if (servers == null || url == null) return;
    onShowThread();
    final opened = await servers.open(
      url: url.toString(),
      viewport: page.viewport == null ? null : serverViewport(page.viewport),
      appearance: page.appearance,
      zoom: page.zoom,
    );
    if (opened == null) return;
    from
      ..close([BrowserPanelTab(id).id])
      ..open(ServerPanelTab(opened.tab));
    _browsers.discard(id);
  }

  void _moveHere(String id) {
    final servers = _servers.value;
    final server = servers?.tab(id);
    final url = Uri.tryParse(server?.url ?? '');
    if (servers == null || url == null) return;
    final page = '${_pagesMade++}';
    _browsers.park(page, (
      url: url,
      zoom: server?.zoomFactor ?? 1,
      viewport: deviceViewport(server?.viewport),
      appearance:
          BrowserAppearance.values.asNameMap()[server?.colorScheme] ??
          BrowserAppearance.system,
      profile: chatSettings.value.browser.profiles.start,
      reach: null,
      muted: false,
    ));
    _browsers.pageOf(page).allowRelay(url);
    if (_floatingServer.value?.tab == id) _floatingServer.value = null;
    _open(BrowserPanelTab(page));
    unawaited(servers.close(id, failure: serverMoveFailed));
  }

  bool _openLink(Uri url) {
    if (!chatSettings.value.browser.openLinksInApp ||
        !showsThread() ||
        state.thread.session == null) {
      return false;
    }
    final page = '${_pagesMade++}';
    _browsers.pageOf(page).openWhenShown(url, mayRelay: true);
    _open(BrowserPanelTab(page));
    return true;
  }

  void _pageAsked(String from, BrowserRequest request) {
    final tab = BrowserPanelTab(from);
    final panel = _threads.values
        .where((panel) => panel.tabs.of(tab.id) != null)
        .firstOrNull;
    if (panel == null) return;
    switch (request) {
      case BrowserPopup():
        _openPopup(panel, from, request);
      case BrowserLeft():
        scheduleMicrotask(() {
          final opener = BrowserPanelTab(_popups[from] ?? '');
          panel.tabs.close([tab.id], next: opener.id);
          release([tab]);
        });
      case BrowserRefused(:final url):
        _refuseLoopback(url);
      case BrowserOffer() || BrowserDialog():
    }
  }

  void _refuseLoopback(Uri url) => _inform(
    'A page asked for ${browserHostOf(url)} on the agent host. Enter the '
    'address yourself to open it.',
  );

  void _downloadEnded(BrowserDownloadEnd download) => switch (download) {
    BrowserSaved(:final path) => _inform('Saved to $path'),
    BrowserSaveFailed(:final name, :final reason) => _fail(
      'Could not save $name: $reason',
    ),
  };

  void _openPopup(_ThreadPanel panel, String from, BrowserPopup popup) {
    final BrowserPopup(:url, :asking) = popup;
    final shown = identical(panel, _threads[state.thread.key]);
    final opener = _browsers.pageOf(from);
    popup.remote = !(shown && state.thread.address == null);
    final relayed = popup.remote && url != null && browserIsLoopback(url);
    if (relayed && !(asking != null && browserIsLoopback(asking))) {
      return _refuseLoopback(url);
    }
    var open = 0;
    for (final BrowserPanelTab(:page)
        in panel.tabs.all.whereType<BrowserPanelTab>()) {
      open += _browsers.windowsOf(page) + (_popups.containsKey(page) ? 1 : 0);
    }
    if (open >= popupLimit) {
      _inform(popupLimitText);
      return;
    }
    final reached =
        !relayed || opener.mayRelay(url) && popup.relayPort == url.port;
    if (popup.window && reached) {
      popup.place = BrowserPlace.window;
      return;
    }
    popup.place = BrowserPlace.tab;
    final page = '${_pagesMade++}';
    _popups[page] = from;
    _browsers
        .pageOf(page, made: popup.engine, profile: opener.profile)
        .openFor(popup, opener);
    final tab = BrowserPanelTab(page);
    shown ? _open(tab) : panel.tabs.open(tab);
  }

  void _open(PanelTab tab) {
    onShowThread();
    tabs.open(tab);
    takeFocus();
  }

  void takeFocus() => WidgetsBinding.instance
    ..addPostFrameCallback((_) {
      if (!tabs.shown || focus.context == null) return;
      final shown = active;
      if (shown is TerminalPanelTab && terminals != null) {
        terminals!.of(shown.active).focus.requestFocus();
      } else if (shown is FilePanelTab && contentFocus.context != null) {
        contentFocus.requestFocus();
      } else if (shown is ThreadPanelTab) {
        if (sideComposer.context == null) {
          _sideAwaitsFocus = shown.thread;
          focus.requestFocus();
        } else {
          _sideAwaitsFocus = null;
          sideComposer.requestFocus();
        }
      } else if (!focus.hasFocus) {
        focus.requestFocus();
      }
    })
    ..scheduleFrame();

  void show(PanelKind kind) {
    final open = active?.kind == kind
        ? active
        : listed.where((tab) => tab.kind == kind).lastOrNull;
    open == null ? add(kind) : _open(open);
  }

  String? addressOf(PanelTab tab) => switch (tab) {
    BrowserPanelTab(:final page) => '${_browsers.memoOf(page)?.url ?? ''}',
    ServerPanelTab(:final tab) => _servers.value?.tab(tab)?.url,
    _ => null,
  };

  bool shows(PanelKind kind) => tabs.shown && active?.kind == kind;

  void add(PanelKind kind) => _open(switch (kind) {
    PanelKind.browser => BrowserPanelTab('${_pagesMade++}'),
    PanelKind.terminal => TerminalPanelTab.of(tabs.freeTerminal()),
    _ => SinglePanelTab(kind),
  });

  void addBrowser(String profile) {
    final page = '${_pagesMade++}';
    _browsers.pageOf(page, profile: profile);
    _open(BrowserPanelTab(page));
  }

  void select(String id) {
    tabs.select(id);
    takeFocus();
  }

  void openFile(String path, {int? line, bool kept = true}) {
    onShowThread();
    files.open(path, line: line);
    tabs.openFile(path, kept: kept);
    takeFocus();
  }

  void _toggleMute(String id) {
    final page = _browsers.pageOf(id);
    unawaited(page.setMuted(!page.muted));
  }

  void duplicate(String page) {
    final from = _browsers.pageOf(page);
    final next = '${_pagesMade++}';
    final memo = from.memo;
    _browsers.park(next, (
      url: memo.url,
      zoom: memo.zoom,
      viewport: memo.viewport,
      appearance: memo.appearance,
      profile: memo.profile,
      reach: memo.reach,
      muted: false,
    ));
    if (memo.url case final url? when from.mayRelay(url)) {
      _browsers.pageOf(next).allowRelay(url);
    }
    _open(BrowserPanelTab(next));
  }

  void release(Iterable<PanelTab> closed) {
    for (final tab in closed) {
      switch (tab) {
        case BrowserPanelTab(:final page):
          if (_floating.value?.page == page) _floating.value = null;
          _popups.remove(page);
          _browsers.discard(page);
        case ServerPanelTab(:final tab):
          unawaited(serverTabs?.close(tab));
        case TerminalPanelTab(terminals: final ids):
          for (final id in ids) {
            _panel.keptTerminals.remove(id);
            unawaited(terminals?.close(id));
          }
        case ThreadPanelTab(:final thread):
          _closeSide(thread);
        case LinkedThreadPanelTab(:final id):
          _dropRead([id]);
        case SinglePanelTab() || FilePanelTab():
      }
    }
  }

  void splitTerminal(Axis split) {
    final tab = active;
    if (tab is! TerminalPanelTab || tab.full) return;
    tabs.update(tab.splitWith(tabs.freeTerminal(), split));
    takeFocus();
  }

  bool canClose(Iterable<String> terminalIds) {
    if (terminalIds.isEmpty || terminals != null) return true;
    _fail(
      'This thread is not connected, so its terminals cannot be closed yet.',
    );
    return false;
  }

  void closeTerminal(String id) {
    unawaited(terminals?.close(id));
    _dropTerminal(_panel, id);
    if (focus.hasFocus) takeFocus();
  }

  void runCommand(String command) {
    final open = terminals;
    if (open == null) return;
    final id = tabs.unseenTerminal();
    _open(TerminalPanelTab.of(id));
    open.of(id).type('$command\r');
  }

  void openTerminal(String id) {
    if (terminals == null) return;
    final held = tabs.all
        .whereType<TerminalPanelTab>()
        .where((tab) => tab.terminals.contains(id))
        .firstOrNull;
    if (held != null) tabs.update(held.activate(id));
    _open(held ?? TerminalPanelTab.of(id));
  }

  @override
  void dispose() {
    _disposed = true;
    state.panelMemory.removeListener(_restorePanels);
    if (Links.inApp == _openLink) Links.inApp = null;
    state.current.removeListener(_threadChanged);
    unawaited(_moves.cancel());
    unawaited(_downloads.cancel());
    _servers.dispose();
    _shells.dispose();
    for (final shown in [_floating, _floatingServer, picked, adding]) {
      shown.dispose();
    }
    for (final panel in _threads.values) {
      panel.dispose();
    }
    if (identical(state.sideChats, this)) state.sideChats = null;
    for (final side in [..._sides.values]) {
      side.close();
    }
    _dropRead(_read.keys);
    focus.dispose();
    contentFocus.dispose();
    sideComposer.dispose();
    _browsers.dispose();
    super.dispose();
  }
}

class ThreadRightPanel extends StatelessWidget {
  const ThreadRightPanel({
    super.key,
    required this.panels,
    required this.diffSettings,
    required this.cardSettings,
    required this.parseDiff,
    required this.onClose,
    required this.onCloseTerminal,
    required this.onAddToChat,
    required this.onOpenDiff,
    this.onConnect,
    this.cards,
    this.openCode,
  });

  final RightPanels panels;
  final DiffSettingsController diffSettings;
  final SessionCardSettingsController cardSettings;
  final PatchParser parseDiff;
  final ValueChanged<List<String>> onClose;
  final ValueChanged<String> onCloseTerminal;
  final ValueChanged<String> onAddToChat;
  final ValueChanged<int> onOpenDiff;
  final VoidCallback? onConnect;
  final AgentCards? cards;
  final ValueChanged<String>? openCode;

  @override
  Widget build(BuildContext context) => GitStatusBuilder(
    state: panels.state,
    builder: (git) => ListenableBuilder(
      listenable: Listenable.merge([
        panels,
        panels.chatSettings,
        panels.state.thread.lineage,
        panels.state.thread.turns,
        panels.state.thread.hostName,
        panels.state.recent,
      ]),
      builder: (context, _) {
        final active = panels.active;
        return RightPanel(
          tabs: panels.tabs,
          all: panels.listed,
          active: active,
          look: _look,
          offers: _offers(git.gitThread, git.status.value?.pullRequest != null),
          onSelect: panels.select,
          onClose: onClose,
          entries: _entries,
          focus: panels.focus,
          settings: diffSettings,
          adding: panels.adding,
          picked: panels.picked,
          child: active == null ? const SizedBox.shrink() : _panel(active),
        );
      },
    ),
  );

  List<PanelOffer> _offers(bool git, bool pullRequest) {
    final project = panels.state.thread.session != null;
    final sideChat = panels.state.thread.sideChatRefusal;
    final profiles = panels.chatSettings.value.browser.profiles.all;
    PanelOffer offer(PanelKind kind, String? missing, String? unavailable) => (
      kind: kind,
      open: () => switch (kind) {
        PanelKind.browser || PanelKind.terminal => panels.add(kind),
        PanelKind.sideChat => unawaited(panels.state.thread.startSideChat()),
        _ => panels.show(kind),
      },
      missing: missing,
      unavailable: unavailable,
      profiles: [
        if (kind == PanelKind.browser && profiles.length > 1)
          for (final BrowserProfile(:id, :name) in profiles)
            (name: name, open: () => panels.addBrowser(id)),
      ],
    );
    return [
      offer(PanelKind.browser, null, null),
      offer(
        PanelKind.terminal,
        project ? null : 'Available when a project is open.',
        'Terminal surfaces are only available from a project thread.',
      ),
      offer(
        PanelKind.files,
        project ? null : 'Available when a project is open.',
        'Files are only available when a project is open.',
      ),
      offer(
        PanelKind.diff,
        panels.state.thread.diffAvailable
            ? null
            : 'Available for Git repositories.',
        'Diff is only available for threads in Git repositories.',
      ),
      offer(
        PanelKind.pullRequest,
        git && pullRequest ? null : 'No pull request on this branch yet.',
        "This thread's branch has no pull request yet.",
      ),
      offer(PanelKind.linked, null, null),
      offer(
        PanelKind.subagents,
        panels.state.thread.lineage.value?.subagents.isNotEmpty ?? false
            ? null
            : 'No subagents in this thread yet.',
        'This thread has no subagents yet.',
      ),
      offer(
        PanelKind.sideChat,
        sideChat == null ? null : 'Available after the first message.',
        sideChat,
      ),
    ];
  }

  SlidingTab _look(PanelTab tab) => (
    title: switch (tab) {
      BrowserPanelTab(:final page) => panels._browsers.titleOf(page).text,
      ServerPanelTab(:final tab) => switch (panels._servers.value?.tab(tab)) {
        final server? => serverTabTitle(server),
        null => PanelKind.browser.label,
      },
      TerminalPanelTab(:final active) => terminalLabel(active),
      FilePanelTab(:final name) => name,
      ThreadPanelTab(:final thread, :final subagent) => sideChatTitle(
        panels._listedSide(thread),
        subagent: subagent,
      ),
      LinkedThreadPanelTab() => panels._titleOf(tab),
      SinglePanelTab(:final kind) => kind.label,
    },
    address: switch (tab) {
      BrowserPanelTab(:final page) => panels._browsers.titleOf(page).address,
      ServerPanelTab(:final tab) =>
        panels._servers.value?.tab(tab)?.title?.isEmpty ?? true,
      _ => false,
    },
    preview: tab is FilePanelTab && !tab.kept,
    status: switch (tab) {
      ThreadPanelTab(:final thread) => sideChatStatus(
        panels._listedSide(thread),
      ),
      BrowserPanelTab(:final page) when panels._browsers.asks(page) => pageAsks,
      _ => null,
    },
    sound: switch (tab) {
      BrowserPanelTab(:final page) when panels._browsers.audible(page) => (
        muted: panels._browsers.muted(page),
        toggle: () => panels._toggleMute(page),
      ),
      _ => null,
    },
    icon: (context, selected) {
      final color = selected ? context.ws.textMuted : context.ws.textFaint;
      return switch (tab) {
        ThreadPanelTab(:final thread, :final subagent) => SideChatIcon(
          panels._listedSide(thread),
          subagent: subagent,
          color: color,
        ),
        BrowserPanelTab(:final page) when panels._browsers.asks(page) => Icon(
          LucideIcons.bell,
          size: WsMetrics.iconSm,
          color: context.ws.warning,
        ),
        _ => Icon(
          switch (tab) {
            FilePanelTab() => LucideIcons.file,
            LinkedThreadPanelTab() => LucideIcons.bot,
            _ => tab.kind.icon,
          },
          size: WsMetrics.iconSm,
          color: color,
        ),
      };
    },
  );

  List<MenuRow> _entries(PanelTab tab, ValueChanged<VoidCallback> choose) =>
      switch (tab) {
        FilePanelTab(:final path, :final kept) => [
          if (!kept)
            MenuRow(
              label: 'Keep open',
              onTap: () => choose(() => panels.tabs.keep(path)),
            ),
          MenuRow(
            label: 'Copy path',
            onTap: () => choose(() => unawaited(_copyPath(path))),
          ),
        ],
        BrowserPanelTab(:final page) => [
          MenuRow(
            label: 'Duplicate',
            onTap: () => choose(() => panels.duplicate(page)),
          ),
          MenuRow(
            label: panels._browsers.muted(page) ? 'Unmute tab' : 'Mute tab',
            onTap: () => choose(() => panels._toggleMute(page)),
          ),
        ],
        ThreadPanelTab(:final thread, :final subagent) => [
          MenuRow(
            label: 'Open in main view',
            disabledReason:
                'The ${subagent ? 'subagent' : 'side chat'} is not loaded yet.',
            onTap: switch (panels._listedSide(thread)) {
              final side? => () => choose(
                () => unawaited(panels.state.openListed(side, inMain: true)),
              ),
              null => null,
            },
          ),
        ],
        LinkedThreadPanelTab() => [
          if (panels._ownOf(tab) case final open?)
            MenuRow(label: 'Open in main view', onTap: () => choose(open)),
        ],
        _ => const [],
      };

  Future<void> _copyPath(String path) async {
    final session = panels.state.thread.session;
    if (session == null) return;
    try {
      final shell = await session.fileShell();
      await Clipboard.setData(ClipboardData(text: '${shell.folder}/$path'));
    } on Object {
      panels._fail('Failed to copy path');
    }
  }

  Future<void> _inMain(SideChat side, VoidCallback then) async {
    if (await side.openInMain()) then();
  }

  Widget _panel(PanelTab tab) {
    const nothing = SizedBox.shrink();
    final state = panels.state;
    final thread = state.thread;
    final session = thread.session;
    switch (tab) {
      case BrowserPanelTab(:final page):
        return BrowserTab(
          key: ValueKey(page),
          page: panels._browsers.pageOf(page),
          defaults: panels.chatSettings.value.browser,
          remote: thread.address != null,
          relay: session,
          history: panels._browsers.historyOf(
            '${thread.address}|${thread.root}',
          ),
          servers: thread.servers,
          onError: panels._fail,
          onInfo: panels._inform,
          onOpenInBrowser: (url) => openInBrowser(state, url.toString()),
          onAttach: (path) {
            if (identical(thread, state.thread)) {
              state.attachPaths.value = [...state.attachPaths.value, path];
            }
          },
          onReveal: (path) => unawaited(Process.run('open', ['-R', path])),
          onFloat: () => panels._floatBrowser(page),
          onMoveToServer:
              session == null || panels._browsers.pageOf(page).incognito
              ? null
              : () => unawaited(panels._moveToServer(page)),
          onAnnotate: (pick) => thread.annotate(
            pick.annotation,
            send: pick.send,
            screenshot: pick.screenshot,
          ),
        );
      case TerminalPanelTab():
        final terminals = panels.terminals;
        if (terminals == null) return nothing;
        return TerminalPanel(
          tab: tab,
          terminals: terminals,
          onActive: (id) => panels.tabs.update(tab.activate(id)),
          onNew: () => panels.add(PanelKind.terminal),
          onSplit: panels.splitTerminal,
          onClose: onCloseTerminal,
        );
      case FilePanelTab() || SinglePanelTab(kind: PanelKind.files):
        if (session == null) return nothing;
        final address = thread.address;
        return FilesPanel(
          session: session,
          files: panels.files,
          onSaved: (where) => panels._inform('Saved to $where'),
          onError: panels._fail,
          local: address == null,
          localHost: state.hostOf(null),
          place: address == null ? null : state.hostLabel?.call(address),
          preferredEditor: () => cardSettings.value.editor,
          onOpened: panels._inform,
          onAddToChat: onAddToChat,
          onOpen: (path) => panels.openFile(path, kept: false),
          onKeep: panels.tabs.keep,
          project: projectName(thread.root ?? ''),
          wrap: diffSettings.value.wordWrap,
          contentFocus: panels.contentFocus,
          onBrowse: () => panels._open(const SinglePanelTab(PanelKind.files)),
          comments: thread.diff.comments,
        );
      case ThreadPanelTab(thread: final id, :final subagent):
        final side = panels._sideOf(id, subagent: subagent);
        return SideChatPane(
          key: ObjectKey(side),
          side: side,
          composerFocus: panels.sideComposer,
          takesFocus: () => panels._sideTakesFocus(id),
          diffSettings: diffSettings,
          onOpenDiff: (turn) =>
              unawaited(_inMain(side, () => onOpenDiff(turn))),
          onRun: (command) =>
              unawaited(_inMain(side, () => panels.runCommand(command))),
          onOpenTerminal: (id) =>
              unawaited(_inMain(side, () => panels.openTerminal(id))),
          onClose: () => onClose([tab.id]),
          subagent: subagent,
          onBack: thread.lineage.value?.subagents.isNotEmpty ?? false
              ? () => panels.show(PanelKind.subagents)
              : null,
          cards: cards,
          chatSettings: panels.chatSettings,
          openCode: openCode,
        );
      case LinkedThreadPanelTab():
        final own = panels._ownOf(tab);
        final linked = panels._readOf(tab)..label = panels._placeOf(tab);
        return LinkedThreadPane(
          key: ObjectKey(linked),
          linked: linked,
          source: session,
          via: thread.hostName.value ?? 'this environment',
          title: panels._titleOf(tab),
          diffSettings: diffSettings,
          onClose: () => onClose([tab.id]),
          onBack: thread.lineage.value?.subagents.isNotEmpty ?? false
              ? () => panels.show(PanelKind.subagents)
              : null,
          onOpenInMain: own,
          onConnect: own == null ? onConnect : null,
          chatSettings: panels.chatSettings,
        );
      case ServerPanelTab(tab: final id):
        final server = panels._servers.value?.tab(id);
        if (session == null || server == null) return nothing;
        return ServerBrowserTab(
          key: ValueKey(server.tab),
          defaults: panels.chatSettings.value.browser,
          session: session,
          tab: server,
          onMoveHere: () => panels._moveHere(server.tab),
          onInfo: panels._inform,
          onPopup: panels._showPopup,
          opener: (url) => openerOf(state, url),
          onFloat: () => panels._floatServer(server.tab),
          onError: panels._fail,
        );
      case SinglePanelTab(kind: PanelKind.pullRequest):
        return PullRequestTab(state: state, diffSettings: diffSettings);
      case SinglePanelTab(kind: PanelKind.linked):
        return LinkedItemsTab(key: ValueKey(thread.key), state: state);
      case SinglePanelTab(kind: PanelKind.diff):
        return DiffView(
          state: state,
          settings: diffSettings,
          onOpenUrl: (url) => unawaited(openInBrowser(state, url)),
          parse: parseDiff,
        );
      case SinglePanelTab():
        return SubagentsPanel(state: state);
    }
  }
}

class FloatingBrowser extends StatelessWidget {
  const FloatingBrowser({super.key, required this.panels});

  final RightPanels panels;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: panels._floating,
    builder: (context, floating, _) {
      final thread = panels.state.thread;
      if (floating == null ||
          thread.session == null ||
          floating.thread != thread.key) {
        return const SizedBox.shrink();
      }
      final page = panels._browsers.pageOf(floating.page);
      if (page.unloadedUrl != null) return const SizedBox.shrink();
      return BrowserMiniPlayer(
        page: page,
        onDock: () => panels._open(BrowserPanelTab(floating.page)),
        onClose: () => panels._floating.value = null,
        onError: panels._fail,
      );
    },
  );
}

class FloatingServerBrowser extends StatelessWidget {
  const FloatingServerBrowser({super.key, required this.panels});

  final RightPanels panels;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([panels, panels._floatingServer]),
    builder: (context, _) {
      final floating = panels._floatingServer.value;
      final thread = panels.state.thread;
      final session = thread.session;
      if (floating == null ||
          session == null ||
          floating.thread != thread.key) {
        return const SizedBox.shrink();
      }
      final tab = panels._servers.value?.tab(floating.tab);
      if (tab == null) return const SizedBox.shrink();
      return BrowserMiniPlayer(
        key: ValueKey(floating.tab),
        view: ServerFloatingView(
          session: session,
          tab: tab,
          onError: panels._fail,
          onInfo: panels._inform,
          onPopup: (id) => panels._showPopup(id, floating: true),
          opener: (url) => openerOf(panels.state, url),
        ),
        onDock: () => panels._selectServer(floating.tab),
        onClose: () => panels._floatingServer.value = null,
        onError: panels._fail,
      );
    },
  );
}
