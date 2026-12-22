import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_engine.dart';
import '../browser/browser_history.dart';
import '../browser/browser_pages.dart';
import '../browser/server_tabs.dart';
import '../diff/diff_model.dart';
import '../diff/diff_view.dart';
import '../diff/diff_settings.dart';
import '../menu.dart';
import '../session/backend.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../terminal/thread_terminal.dart' show terminalLabel;
import '../terminal/thread_terminals.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart' show Links;
import 'browser_mini_player.dart';
import 'browser_tab.dart';
import 'chat_settings.dart';
import 'files_panel.dart';
import 'git_actions.dart';
import 'linked_items.dart';
import 'panel_tabs.dart';
import 'pull_request_tab.dart';
import 'right_panel.dart';
import 'server_browser_tab.dart';
import 'session_card_settings.dart';
import 'session_menus.dart';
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

  void dispose() {
    tabs.dispose();
    files.dispose();
  }
}

class RightPanels extends ChangeNotifier {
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
    _browsers.addListener(notifyListeners);
    _moves = state.threadMoves.listen(_threadMoved);
  }

  final SessionState state;
  final ChatSettingsController chatSettings;
  final VoidCallback onShowThread;
  final bool Function() showsThread;
  final BrowserPages _browsers;
  final _threads = <ThreadKey, _ThreadPanel>{};
  var _pagesMade = 0;
  late final StreamSubscription<ThreadMove> _moves;

  final focus = FocusNode(debugLabel: 'right panel');
  final contentFocus = FocusNode(debugLabel: 'file contents');
  final adding = ValueNotifier(0);
  final picked = ValueNotifier(const <String>{});
  final _floating = ValueNotifier<({ThreadKey thread, String page})?>(null);
  final _floatingServer = ValueNotifier<({ThreadKey thread, String tab})?>(
    null,
  );
  late final _servers = _SessionTool(_listServerTabs, (tabs) => tabs.dispose());
  late final _shells = _SessionTool(
    (session) =>
        ThreadTerminals(session, onError: _fail, onExit: closeTerminal),
    (terminals) => terminals.dispose(),
  );

  void _fail(String text) => state.notify(NoticeLevel.error, text);

  void _inform(String text) => state.notify(NoticeLevel.info, text);

  _ThreadPanel get _panel => _panelOf(state.thread.key);

  _ThreadPanel _panelOf(ThreadKey key) => _threads.putIfAbsent(key, () {
    final panel = _ThreadPanel();
    panel.tabs.addListener(() => _tabsChanged(panel));
    return panel;
  });

  PanelTabs get tabs => _panel.tabs;

  FilesController get files => _panel.files;

  bool get _git => state.thread.git.value.gitThread;

  List<PanelTab> get listed => [
    for (final tab in tabs.all)
      if (_git || !tab.kind.needsGit) tab,
  ];

  PanelTab? get active {
    final active = tabs.active;
    return active == null || _git || !active.kind.needsGit
        ? active
        : listed.lastOrNull;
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
    final ids = {for (final tab in panel.tabs.all) tab.id};
    if (!picked.value.every(ids.contains)) picked.value = const {};
    notifyListeners();
  }

  void _threadChanged() {
    picked.value = const {};
    _servers.dispose();
    _shells.dispose();
    notifyListeners();
  }

  void _threadMoved(ThreadMove move) {
    final (:from, :to) = move;
    if (from == state.thread.key) return;
    final panel = _threads.remove(from);
    if (panel == null) return;
    if (to == null) {
      for (final tab in panel.tabs.all.whereType<BrowserPanelTab>()) {
        _browsers.discard(tab.page);
      }
      panel.dispose();
    } else {
      _threads.remove(to)?.dispose();
      _threads[to] = panel;
      notifyListeners();
    }
  }

  void _serverTabsChanged() {
    final servers = _servers.value;
    if (servers == null) return;
    tabs.listServers(servers.tabs.map((tab) => tab.tab));
    final floating = _floatingServer.value;
    if (floating != null && servers.tab(floating.tab) == null) {
      _floatingServer.value = null;
    }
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
    if (_floatingServer.value?.tab == id) _floatingServer.value = null;
    _open(ServerPanelTab(id));
  }

  void _floatServer(String id) {
    final thread = state.thread;
    if (thread.session == null) return;
    _floating.value = null;
    if (tabs.active?.id == ServerPanelTab(id).id) tabs.hide();
    _floatingServer.value = (thread: thread.key, tab: id);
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
    final url = page.status.url;
    if (servers == null || url == null) return;
    onShowThread();
    final opened = await servers.open(
      url: url.toString(),
      viewport: page.viewport == null ? null : serverViewport(page.viewport),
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
    _browsers.pageOf(page)
      ..setViewport(deviceViewport(server?.viewport))
      ..openWhenShown(url);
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
    _browsers.pageOf(page).openWhenShown(url);
    _open(BrowserPanelTab(page));
    return true;
  }

  void _open(PanelTab tab) {
    onShowThread();
    if (tab is BrowserPanelTab && _floating.value?.page == tab.page) {
      _floating.value = null;
    }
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

  bool shows(PanelKind kind) => tabs.shown && active?.kind == kind;

  void add(PanelKind kind) => _open(switch (kind) {
    PanelKind.browser => BrowserPanelTab('${_pagesMade++}'),
    PanelKind.terminal => TerminalPanelTab.of(tabs.freeTerminal()),
    _ => SinglePanelTab(kind),
  });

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

  void duplicate(String page) {
    final from = _browsers.pageOf(page);
    final next = '${_pagesMade++}';
    if (from.status.url case final url?) {
      _browsers.pageOf(next)
        ..setViewport(from.viewport)
        ..openWhenShown(url);
    }
    _open(BrowserPanelTab(next));
  }

  void release(Iterable<PanelTab> closed) {
    for (final tab in closed) {
      switch (tab) {
        case BrowserPanelTab(:final page):
          if (_floating.value?.page == page) _floating.value = null;
          _browsers.discard(page);
        case ServerPanelTab(:final tab):
          unawaited(serverTabs?.close(tab));
        case TerminalPanelTab(terminals: final ids):
          for (final id in ids) {
            unawaited(terminals?.close(id));
          }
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
    for (final tab in tabs.all.whereType<TerminalPanelTab>()) {
      if (!tab.terminals.contains(id)) continue;
      final left = tab.without(id);
      left == null ? tabs.close([tab.id]) : tabs.update(left);
      if (focus.hasFocus) takeFocus();
      return;
    }
  }

  Future<void> runCommand(String command) async {
    final session = state.thread.session;
    if (session == null) return;
    final List<String> held;
    try {
      held = await session.terminals();
    } on Object catch (error) {
      return _fail('The command did not run: $error');
    }
    if (!identical(state.thread.session, session)) {
      return _fail('The command did not run: its thread was closed.');
    }
    final id = tabs.freeTerminal(held);
    _open(TerminalPanelTab.of(id));
    terminals?.of(id).type('$command\r');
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
    if (Links.inApp == _openLink) Links.inApp = null;
    state.current.removeListener(_threadChanged);
    unawaited(_moves.cancel());
    _servers.dispose();
    _shells.dispose();
    for (final shown in [_floating, _floatingServer, picked, adding]) {
      shown.dispose();
    }
    for (final panel in _threads.values) {
      panel.dispose();
    }
    focus.dispose();
    contentFocus.dispose();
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
  });

  final RightPanels panels;
  final DiffSettingsController diffSettings;
  final SessionCardSettingsController cardSettings;
  final PatchParser parseDiff;
  final ValueChanged<List<String>> onClose;
  final ValueChanged<String> onCloseTerminal;
  final ValueChanged<String> onAddToChat;

  @override
  Widget build(BuildContext context) => GitStatusBuilder(
    state: panels.state,
    builder: (git) => ListenableBuilder(
      listenable: Listenable.merge([
        panels,
        panels.chatSettings,
        panels.state.thread.lineage,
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
    PanelOffer offer(PanelKind kind, String? missing, String? unavailable) => (
      kind: kind,
      open: () => switch (kind) {
        PanelKind.browser || PanelKind.terminal => panels.add(kind),
        _ => panels.show(kind),
      },
      missing: missing,
      unavailable: unavailable,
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
        git ? null : 'Available for Git repositories.',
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
    ];
  }

  SlidingTab _look(PanelTab tab) => (
    title: switch (tab) {
      BrowserPanelTab(:final page) => panels._browsers.titleOf(page),
      ServerPanelTab(:final tab) => switch (panels._servers.value?.tab(tab)) {
        final server? => serverTabTitle(server),
        null => PanelKind.browser.label,
      },
      TerminalPanelTab(:final active) => terminalLabel(active),
      FilePanelTab(:final name) => name,
      SinglePanelTab(:final kind) => kind.label,
    },
    preview: tab is FilePanelTab && !tab.kept,
    icon: (context, selected) => Icon(
      tab is FilePanelTab ? LucideIcons.file : tab.kind.icon,
      size: WsMetrics.iconSm,
      color: selected ? context.ws.textMuted : context.ws.textFaint,
    ),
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
          onMoveToServer: session == null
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
          onComment: (comment) => thread.diff.comments.value = [
            ...thread.diff.comments.value,
            comment,
          ],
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
