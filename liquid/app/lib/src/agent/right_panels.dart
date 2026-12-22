import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../browser/browser_engine.dart';
import '../browser/browser_history.dart';
import '../browser/browser_pages.dart';
import '../browser/server_tabs.dart';
import '../diff/diff_model.dart';
import '../diff/diff_panel.dart';
import '../diff/diff_settings.dart';
import '../rust/api/browser.dart';
import '../rust/api/details.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../terminal/terminal_panel.dart';
import '../terminal/thread_terminals.dart';
import '../workspace/section/section_links.dart' show Links;
import 'browser_mini_player.dart';
import 'browser_tab.dart';
import 'chat_settings.dart';
import 'files_panel.dart';
import 'git_actions.dart';
import 'linked_items.dart';
import 'pull_request_tab.dart';
import 'right_panel.dart';
import 'server_browser_tab.dart';
import 'session_card_settings.dart';
import 'session_menus.dart';

class _SessionTool<T extends ChangeNotifier> {
  _SessionTool(this._create);

  final T Function(SessionBackend session) _create;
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
    value?.dispose();
    value = null;
    _session = null;
  }
}

class RightPanels {
  RightPanels({
    required this.state,
    required BrowserEngineFactory engine,
    required this.chatSettings,
    required this.onShowThread,
    required this.showsThread,
  }) : _browsers = BrowserPages(
         engine,
         histories: browserHistories,
         defaults: () => chatSettings.value.browser,
       ) {
    Links.inApp = _openLink;
    state.current.addListener(_threadChanged);
    _moves = state.threadMoves.listen(_threadMoved);
  }

  final SessionState state;
  final ChatSettingsController chatSettings;
  final VoidCallback onShowThread;
  final bool Function() showsThread;
  final BrowserPages _browsers;
  final _pageIds = <ThreadKey, String>{};
  var _pagesMade = 0;
  late final StreamSubscription<ThreadMove> _moves;

  final tab = ValueNotifier<RightTab?>(null);
  final files = FilesController();
  final _floating = ValueNotifier<ThreadKey?>(null);
  final _server = ValueNotifier<String?>(null);
  final _floatingServer = ValueNotifier<({ThreadKey thread, String tab})?>(
    null,
  );
  late final _servers = _SessionTool(_listServerTabs);
  late final _shells = _SessionTool(
    (session) => ThreadTerminals(session, onError: _fail),
  );

  void _fail(String text) => state.notify(NoticeLevel.error, text);

  void _inform(String text) => state.notify(NoticeLevel.info, text);

  ThreadTerminals? get terminals => _shells.of(state.thread.session);

  ServerTabs? get serverTabs => _servers.of(state.thread.session);

  ServerTabs _listServerTabs(SessionBackend session) {
    final tabs = ServerTabs(session, onReveal: _reveal, onError: _fail)
      ..addListener(_serverTabsChanged);
    unawaited(tabs.start());
    return tabs;
  }

  void _threadChanged() {
    _servers.dispose();
    _shells.dispose();
  }

  void _threadMoved(ThreadMove move) {
    final (:from, :to) = move;
    if (from == state.thread.key) return;
    final page = _pageIds.remove(from);
    if (page == null) return;
    if (to == null) {
      _browsers.discard(page);
    } else {
      _pageIds[to] = page;
    }
  }

  void _serverTabsChanged() {
    final tabs = _servers.value;
    if (tabs == null) return;
    final shown = _server.value;
    if (tab.value == RightTab.server &&
        (shown == null || tabs.tab(shown) == null)) {
      _floating.value = null;
      tab.value = RightTab.browser;
    }
    final floating = _floatingServer.value;
    if (floating != null && tabs.tab(floating.tab) == null) {
      _floatingServer.value = null;
    }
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
    onShowThread();
    _showServer(id);
  }

  void _showServer(String id) {
    if (_floatingServer.value?.tab == id) _floatingServer.value = null;
    _server.value = id;
    tab.value = RightTab.server;
  }

  void _floatServer(String id) {
    final thread = state.thread;
    if (thread.session == null) return;
    _floating.value = null;
    if (tab.value == RightTab.server && _server.value == id) tab.value = null;
    _floatingServer.value = (thread: thread.key, tab: id);
  }

  void _floatBrowser() {
    _floatingServer.value = null;
    final thread = state.thread;
    _floating.value = thread.session == null ? null : thread.key;
    tab.value = null;
  }

  Future<void> _moveToServer() async {
    final tabs = serverTabs;
    final thread = state.thread.key;
    final page = _browserPage;
    final url = page.status.url;
    if (tabs == null || url == null) return;
    onShowThread();
    final opened = await tabs.open(
      url: url.toString(),
      viewport: page.viewport == null ? null : serverViewport(page.viewport),
    );
    if (opened == null) return;
    _showServer(opened.tab);
    if (_pageIds.remove(thread) case final id?) _browsers.discard(id);
  }

  void _moveHere(String id) {
    final tabs = _servers.value;
    final server = tabs?.tab(id);
    final url = Uri.tryParse(server?.url ?? '');
    if (tabs == null || url == null) return;
    _browserPage
      ..setViewport(deviceViewport(server?.viewport))
      ..openWhenShown(url);
    if (_floatingServer.value?.tab == id) _floatingServer.value = null;
    select(RightTab.browser);
    unawaited(tabs.close(id, failure: serverMoveFailed));
  }

  BrowserPage get _browserPage => _browsers.pageOf(
    _pageIds.putIfAbsent(state.thread.key, () => '${_pagesMade++}'),
  );

  bool _openLink(Uri url) {
    if (!chatSettings.value.browser.openLinksInApp ||
        !showsThread() ||
        state.thread.session == null) {
      return false;
    }
    _browserPage.openWhenShown(url);
    select(RightTab.browser);
    return true;
  }

  void select(RightTab next) {
    onShowThread();
    if (next == RightTab.browser) _floating.value = null;
    tab.value = next;
    if (next == RightTab.terminal) {
      if (terminals case final open? when open.terminals.isEmpty) {
        unawaited(open.add());
      }
    }
  }

  bool shows(RightTab wanted) => switch (tab.value) {
    null => false,
    final tab =>
      shownRightTab(tab, git: state.thread.git.value.gitThread) == wanted,
  };

  void openFile(String path, {int? line}) {
    onShowThread();
    files.open(path, line: line);
    tab.value = RightTab.files;
  }

  void runScript(BridgeProjectScript script) {
    final open = terminals;
    if (open == null) return;
    onShowThread();
    tab.value = RightTab.terminal;
    if (!open.full) unawaited(open.add());
    open.active?.type(' ${script.command}\r');
  }

  void dispose() {
    if (Links.inApp == _openLink) Links.inApp = null;
    state.current.removeListener(_threadChanged);
    unawaited(_moves.cancel());
    for (final shown in [tab, files, _floating, _server, _floatingServer]) {
      shown.dispose();
    }
    _threadChanged();
    _browsers.disposeAll();
  }
}

class ThreadRightPanel extends StatelessWidget {
  const ThreadRightPanel({
    super.key,
    required this.panels,
    required this.tab,
    required this.diffSettings,
    required this.cardSettings,
    required this.parseDiff,
    required this.onCloseDiff,
    required this.onAddToChat,
  });

  final RightPanels panels;
  final RightTab tab;
  final DiffSettingsController diffSettings;
  final SessionCardSettingsController cardSettings;
  final PatchParser parseDiff;
  final VoidCallback onCloseDiff;
  final ValueChanged<String> onAddToChat;

  @override
  Widget build(BuildContext context) {
    final tabs = panels.serverTabs;
    return GitStatusBuilder(
      state: panels.state,
      builder: (git) => ListenableBuilder(
        listenable: Listenable.merge([
          ?tabs,
          panels._server,
          panels.chatSettings,
        ]),
        builder: (context, _) {
          final shown = shownRightTab(tab, git: git.gitThread);
          return RightPanel(
            tab: shown,
            git: git.gitThread,
            onTab: panels.select,
            servers: [
              for (final server
                  in tabs?.tabs ?? const <BridgeServerBrowserTab>[])
                (id: server.tab, title: serverTabTitle(server)),
            ],
            server: panels._server.value,
            onServer: panels._selectServer,
            onCloseServer: (id) => unawaited(tabs?.close(id)),
            child: _panel(shown) ?? const SizedBox.shrink(),
          );
        },
      ),
    );
  }

  Widget? _panel(RightTab tab) {
    final state = panels.state;
    final thread = state.thread;
    final session = thread.session;
    switch (tab) {
      case RightTab.diff:
        return DiffPanel(
          state: state,
          settings: diffSettings,
          parse: parseDiff,
          onClose: onCloseDiff,
        );
      case RightTab.browser:
        return BrowserTab(
          page: panels._browserPage,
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
          onFloat: panels._floatBrowser,
          onMoveToServer: session == null
              ? null
              : () => unawaited(panels._moveToServer()),
          onAnnotate: (pick) => thread.annotate(
            pick.annotation,
            send: pick.send,
            screenshot: pick.screenshot,
          ),
        );
      case RightTab.terminal:
        final terminals = panels.terminals;
        return terminals == null
            ? null
            : TerminalPanel(
                terminals: terminals,
                confirmClose: (context, terminal) =>
                    confirmCloseTerminal(context, state.chatSettings, terminal),
              );
      case RightTab.pullRequest:
        return PullRequestTab(state: state, diffSettings: diffSettings);
      case RightTab.linked:
        return LinkedItemsTab(key: ValueKey(thread.key), state: state);
      case RightTab.files:
        if (session == null) return null;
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
        );
      case RightTab.server:
        final id = panels._server.value;
        final server = id == null ? null : panels._servers.value?.tab(id);
        if (session == null || server == null) return null;
        return ServerBrowserTab(
          key: ValueKey(server.tab),
          defaults: panels.chatSettings.value.browser,
          session: session,
          tab: server,
          onMoveHere: () => panels._moveHere(server.tab),
          onFloat: () => panels._floatServer(server.tab),
          onError: panels._fail,
        );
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
      if (thread.session == null || floating != thread.key) {
        return const SizedBox.shrink();
      }
      final page = panels._browserPage;
      if (page.unloadedUrl != null) return const SizedBox.shrink();
      return BrowserMiniPlayer(
        page: page,
        onDock: () => panels.select(RightTab.browser),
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
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: panels._floatingServer,
    builder: (context, floating, _) {
      final thread = panels.state.thread;
      final session = thread.session;
      if (floating == null ||
          session == null ||
          floating.thread != thread.key) {
        return const SizedBox.shrink();
      }
      return BrowserMiniPlayer(
        key: ValueKey(floating.tab),
        view: ServerFloatingView(session: session, tab: floating.tab),
        onDock: () => panels._selectServer(floating.tab),
        onClose: () => panels._floatingServer.value = null,
        onError: panels._fail,
      );
    },
  );
}
