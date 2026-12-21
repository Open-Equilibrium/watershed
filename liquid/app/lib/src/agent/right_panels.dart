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
import 'browser_mini_player.dart';
import 'browser_tab.dart';
import 'chat_settings.dart';
import 'files_panel.dart';
import 'git_actions.dart';
import 'pull_request_tab.dart';
import 'right_panel.dart';
import 'server_browser_tab.dart';
import 'session_card_settings.dart';
import 'session_menus.dart';

class RightPanels {
  RightPanels({
    required this.state,
    required BrowserEngineFactory engine,
    required this.chatSettings,
    required this.onShowThread,
  }) : _browsers = BrowserPages(engine, histories: browserHistories);

  final SessionState state;
  final ChatSettingsController chatSettings;
  final VoidCallback onShowThread;
  final BrowserPages _browsers;

  final tab = ValueNotifier<RightTab?>(null);
  final files = FilesController();
  final _floating = ValueNotifier<String?>(null);
  final _server = ValueNotifier<String?>(null);
  final _floatingServer = ValueNotifier<({String thread, String tab})?>(null);
  ServerTabs? _serverTabs;
  SessionBackend? _serverSession;
  ThreadTerminals? _terminals;
  SessionBackend? _terminalSession;
  var _disposed = false;

  void _fail(String text) => state.notify(NoticeLevel.error, text);

  void _inform(String text) => state.notify(NoticeLevel.info, text);

  ThreadTerminals? get terminals {
    final session = state.thread.session;
    if (session == null) return null;
    if (!identical(session, _terminalSession)) {
      _terminals?.dispose();
      _terminals = null;
      _terminalSession = session;
    }
    return _terminals ??= ThreadTerminals(session, onError: _fail);
  }

  ServerTabs? get serverTabs {
    final session = state.thread.session;
    if (!identical(session, _serverSession)) {
      _serverTabs?.dispose();
      _serverTabs = null;
      _serverSession = session;
      if (session == null) return null;
      final tabs = _serverTabs = ServerTabs(
        session,
        onReveal: _reveal,
        onError: _fail,
      )..addListener(_serverTabsChanged);
      unawaited(tabs.start());
    }
    return _serverTabs;
  }

  void _serverTabsChanged() {
    final tabs = _serverTabs;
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
    final thread = state.thread.session?.id;
    if (thread == null) return;
    _floating.value = null;
    if (tab.value == RightTab.server && _server.value == id) tab.value = null;
    _floatingServer.value = (thread: thread, tab: id);
  }

  void _floatBrowser() {
    _floatingServer.value = null;
    _floating.value = state.thread.session?.id;
    tab.value = null;
  }

  Future<void> _moveToServer() async {
    final tabs = serverTabs;
    final thread = state.thread.session?.id;
    final page = _browserPage;
    final url = page.status.url;
    if (tabs == null || thread == null || url == null) return;
    onShowThread();
    final opened = await tabs.open(
      url: url.toString(),
      viewport: page.viewport == null ? null : serverViewport(page.viewport),
    );
    if (opened == null || _disposed) return;
    _showServer(opened.tab);
    _browsers.discard(thread);
  }

  void _moveHere(String id) {
    final tabs = _serverTabs;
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

  BrowserPage get _browserPage => _browsers.pageOf(state.thread.key.thread);

  void threadDeleted() {
    if (state.threadDeleted.value case final id?) _browsers.discard(id);
  }

  void threadArchived(String id) {
    if (id != state.thread.key.thread) _browsers.discard(id);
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
    _disposed = true;
    for (final shown in [tab, files, _floating, _server, _floatingServer]) {
      shown.dispose();
    }
    _serverTabs?.dispose();
    _terminals?.dispose();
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
        listenable: Listenable.merge([?tabs, panels._server]),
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
          remote: thread.address != null,
          relay: session,
          history: panels._browsers.historyOf(
            '${thread.address}|${thread.root}',
          ),
          servers: thread.servers,
          onError: panels._fail,
          onInfo: panels._inform,
          onOpenInBrowser: (url) => openInBrowser(state, url.toString()),
          onAttach: (path) =>
              state.attachPaths.value = [...state.attachPaths.value, path],
          onReveal: (path) => unawaited(Process.run('open', ['-R', path])),
          onFloat: panels._floatBrowser,
          onMoveToServer: session == null
              ? null
              : () => unawaited(panels._moveToServer()),
          onAnnotate: (pick) => state.annotate(
            pick.annotation,
            send: pick.send,
            screenshot: pick.screenshot,
          ),
        );
      case RightTab.terminal:
        final terminals = panels.terminals;
        return terminals == null ? null : TerminalPanel(terminals: terminals);
      case RightTab.pullRequest:
        return PullRequestTab(state: state, diffSettings: diffSettings);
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
        final server = id == null ? null : panels._serverTabs?.tab(id);
        if (session == null || server == null) return null;
        return ServerBrowserTab(
          key: ValueKey(server.tab),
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
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([panels._floating, panels.state.open]),
    builder: (context, _) {
      final thread = panels._floating.value;
      if (thread == null || thread != panels.state.thread.session?.id) {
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
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([panels._floatingServer, panels.state.open]),
    builder: (context, _) {
      final floating = panels._floatingServer.value;
      final session = panels.state.thread.session;
      if (floating == null ||
          session == null ||
          floating.thread != session.id) {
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
