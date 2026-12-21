import 'dart:async';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent_hosts/agent_hosts.dart';
import '../agent_hosts/agent_hosts_pane.dart';
import '../appearance.dart';
import '../browser/browser_engine.dart';
import '../browser/browser_history.dart';
import '../browser/browser_pages.dart';
import '../browser/browser_webkit.dart';
import '../browser/server_tabs.dart';
import '../capabilities/area_state.dart';
import '../capabilities/area_view.dart';
import '../capabilities/command_finds.dart';
import '../capabilities/dialogs.dart' show newSkillAsked;
import '../capabilities/glyphs.dart';
import '../capabilities/sidebar.dart';
import '../capabilities/sync_report.dart' show serverName;
import 'right_panel.dart';
import '../diff/diff_model.dart';
import '../diff/diff_panel.dart';
import '../diff/diff_settings.dart';
import 'chat_settings.dart';
import 'citation_text.dart';
import 'layout_settings.dart';
import '../diff/diff_view.dart';
import '../session/turn_scope.dart';
import '../rust/api/browser.dart';
import '../rust/api/details.dart';
import '../rust/api/thread_tools.dart';
import '../session/agents_state.dart';
import '../session/assistant_citation.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../terminal/terminal_panel.dart';
import '../terminal/thread_terminals.dart';
import 'browser_mini_player.dart';
import 'browser_tab.dart';
import 'server_browser_tab.dart';
import 'file_picker.dart';
import 'files_panel.dart';
import 'git_actions.dart';
import 'project_search.dart';
import 'pull_request_tab.dart';
import 'session_menus.dart';
import 'session_header.dart';
import 'shell_menus.dart';
import 'side_pages.dart';
import '../settings_file.dart';
import '../session/backend.dart';
import '../settings/host_pages.dart';
import '../settings/worktrees_pane.dart';
import '../settings/client_pages.dart';
import '../settings/projects_pane.dart';
import '../settings/providers_pane.dart';
import '../settings/source_control_pane.dart';
import '../settings_page.dart';
import '../settings/first_start.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/shortcut_reveal.dart';
import '../shortcuts/shortcut_store.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../theme/tumbled.dart';
import '../workspace/moved_rows_notice.dart';
import '../workspace/repository_add_dialog.dart';
import '../workspace/repository_list.dart';
import '../workspace/repository_source_actions.dart';
import '../workspace/source_page.dart';
import '../workspace/automations.dart';
import '../workspace/history_dialog.dart';
import '../workspace/page_history.dart';
import '../workspace/workspace_general.dart';
import '../workspace/command_center.dart';
import '../workspace/roles.dart';
import '../workspace/page_view.dart';
import '../workspace/app_page.dart';
import '../workspace/table_page.dart';
import '../workspace/workspaces.dart';
import '../workspace/missing_workspace.dart';
import '../workspace/workspace_state.dart';
import 'action_area.dart';
import 'chat_view.dart';
import 'checkout_pull_request.dart';
import 'command_center_entry.dart';
import 'handoff_dialog.dart';
import 'project_picker.dart';
import 'rail.dart';
import 'session_card_area.dart';
import 'session_card_settings.dart';
import 'archive_pane.dart';
import 'sidebar.dart';
import 'statistics_panel.dart';
import 'status_bar.dart';
import 'agent_cards.dart';

class AgentShell extends StatefulWidget {
  const AgentShell({
    super.key,
    this.state,
    this.workspace,
    this.workspaceProblem,
    this.workspaces,
    this.agentProblem,
    this.shortcuts,
    this.diffSettings,
    this.chatSettings,
    this.cardSettings,
    this.layout,
    this.otherSettings = const [],
    this.appearance,
    this.agentHosts,
    this.capabilities,
    this.settings,
    this.parseDiff = parsePatchInBackground,
    this.browserEngine,
  });

  final SessionState? state;

  final WorkspaceState? workspace;
  final String? workspaceProblem;

  final Workspaces? workspaces;

  final String? agentProblem;

  final AppearanceController? appearance;

  final ShortcutController? shortcuts;

  final DiffSettingsController? diffSettings;

  final ChatSettingsController? chatSettings;

  final SessionCardSettingsController? cardSettings;

  final LayoutSettingsController? layout;

  final List<SavedSettings<Object?>> otherSettings;

  final AgentHostsController? agentHosts;

  final CapabilitiesState? capabilities;

  final ValueNotifier<SettingsSection?>? settings;

  final PatchParser parseDiff;

  final BrowserEngineFactory? browserEngine;

  @override
  State<AgentShell> createState() => _AgentShellState();
}

const _toggleStart =
    railWidth +
    WsMetrics.space3 +
    WsMetrics.widthCommandEntry +
    WsMetrics.space2;

class _AgentShellState extends State<AgentShell> {
  final _composerFocus = FocusNode(debugLabel: 'composer');

  final _rightTab = ValueNotifier<RightTab?>(null);
  final _floating = ValueNotifier<String?>(null);
  final _serverTab = ValueNotifier<String?>(null);
  final _floatingServer = ValueNotifier<({String thread, String tab})?>(null);
  ServerTabs? _serverTabs;
  SessionBackend? _serverSession;
  ThreadTerminals? _terminals;
  SessionBackend? _terminalSession;
  StreamSubscription<String>? _archived;
  late final _browsers = BrowserPages(
    widget.browserEngine ?? webKitBrowserEngine,
    histories: browserHistories,
  );
  final _card = CardVisibility();
  final _cardToggleFocus = FocusNode(debugLabel: 'session card');
  late final _settings =
      widget.settings ?? ValueNotifier<SettingsSection?>(null);
  final _focus = FocusNode(debugLabel: 'shell');
  final _finding = ValueNotifier(false);
  late final _cards = widget.state == null || widget.workspace == null
      ? null
      : AgentCards(state: widget.state!, workspace: widget.workspace!);
  late final _shortcuts = widget.shortcuts ?? ShortcutController.memory();
  late final _diffSettings = widget.diffSettings ?? DiffSettingsController();
  late final _chatSettings = widget.chatSettings ?? ChatSettingsController();
  late final _cardSettings =
      widget.cardSettings ?? SessionCardSettingsController();
  late final _layout = widget.layout ?? LayoutSettingsController();

  late final _saved = <SavedSettings<Object?>?>[
    _shortcuts,
    _diffSettings,
    _chatSettings,
    _cardSettings,
    _layout,
    widget.appearance,
    ...widget.otherSettings,
  ];

  final _saveFailure = ValueNotifier<SaveFailure?>(null);

  final _hooks =
      <
        (
          SavedSettings<Object?>,
          void Function(String problem),
          void Function(String? failure),
        )
      >[];

  late final _lifecycle = AppLifecycleListener(
    onInactive: _dropPendingPlacements,
    onHide: _dropPendingPlacements,
    onExitRequested: () async {
      await widget.state?.dispose();
      await widget.workspace?.drain();
      await widget.workspace?.dispose();
      return AppExitResponse.exit;
    },
  );

  @override
  void initState() {
    super.initState();
    widget.workspaces?.shellMounted();
    widget.state?.githubProjects.addListener(_offerRepositories);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _offerRepositories();
    });
    HardwareKeyboard.instance.addHandler(_liquidTap);
    HardwareKeyboard.instance.addHandler(_keyDown);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pointer);
    for (final other in [
      _commandCenter,
      _automations,
      _filePicker,
      _projectSearch,
      ?widget.workspace?.pageHistory,
      ?widget.workspace?.history,
    ]) {
      other.addListener(_overlaid);
    }
    _lifecycle;
    if (widget.capabilities case final caps?) unawaited(caps.load());
    _diffSettings.addListener(_hideWhitespace);
    _hideWhitespace();
    if (widget.state case final state?) {
      state.hostLabel = _hostName;
      state.current.addListener(_threadChanged);
      _bindThread();
      state.composerDrafts
        ..createWith(
          (value) => CitationText.fromValue(value, onOpen: _openCitation),
        )
        ..addListener(_composerChanged);
      state.threadDeleted.addListener(_threadDeleted);
      _archived = state.threadArchived.listen(_threadArchived);
      unawaited(state.loadStart());
    }
    widget.workspace?.open.addListener(_pageOpened);
    widget.workspace?.notify = widget.state?.notify;
    final askState = widget.state;
    widget.workspace?.askLiquid = askState == null
        ? null
        : (draft) =>
              unawaited(_chooseThread(askState, builtIn: true, draft: draft));
    widget.workspace?.askTide = askState == null
        ? null
        : (request) => _askTideNow(askState, request);
    for (final settings in _saved.nonNulls) {
      void report(String problem) => widget.state != null
          ? widget.state!.notify(NoticeLevel.error, problem)
          : widget.workspace?.report(problem);
      void outcome(String? failure) => _saveOutcome(settings, failure);
      settings.report = report;
      settings.saveOutcome = outcome;
      _hooks.add((settings, report, outcome));
    }
    if (_shortcuts.firstStart) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _askProfile());
    }
  }

  Future<void> _askProfile() async {
    if (widget.state?.thread.request.value != null) return;
    final profile = await askProfile(context);
    if (profile == null) return;
    await _shortcuts.change(_shortcuts.value.choose(profile));
  }

  void _saveOutcome(Object settings, String? failure) {
    if (failure != null) {
      _saveFailure.value = (settings: settings, text: failure);
    } else if (_saveFailure.value?.settings == settings) {
      _saveFailure.value = null;
    }
  }

  void _overlaid() {
    final shown = [
      _commandCenter.value,
      widget.workspace?.history.value != null,
      _automations.value,
      widget.workspace?.pageHistory.value != null,
      _filePicker.value,
      _projectSearch.value,
    ];
    if (shown.contains(true)) _settings.value = null;
  }

  void _toggleSettings() {
    _settings.value = _settings.value == null ? _firstSection : null;
    if (_settings.value == null) _focus.requestFocus();
  }

  SettingsSection get _firstSection => widget.appearance != null
      ? SettingsSection.appearance
      : SettingsSection.shortcuts;

  void _requestChanged() {
    if (widget.state!.thread.request.value == null &&
        _shortcuts.firstStart &&
        ModalRoute.of(context)!.isCurrent) {
      unawaited(_askProfile());
    }
  }

  void _composerChanged() => setState(() {});

  ThreadSession? _bound;

  void _bindThread() {
    _bound?.request.removeListener(_requestChanged);
    final thread = widget.state?.thread;
    thread?.request.addListener(_requestChanged);
    _bound = thread;
  }

  void _threadChanged() {
    final before = _bound?.key;
    _bindThread();
    if (_bound?.key != before) _follow(RailItem.messages);
  }

  void _addToChat(String mention) {
    final drafts = widget.state!.composerDrafts;
    final text = withMention(drafts.composer.text, mention);
    drafts.write(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      ),
    );
    _composerFocus.requestFocus();
  }

  void _hideWhitespace() => widget.state?.thread.diff.hideWhitespace.value =
      _diffSettings.value.hideWhitespace;

  void _offerRepositories() {
    final state = widget.state;
    final workspace = widget.workspace;
    if (state == null ||
        workspace == null ||
        !state.githubProjects.value ||
        movedRowsNotice.noticed) {
      return;
    }
    final area =
        workspace.open.value?.area ?? workspace.areas.value.firstOrNull?.id;
    if (area == null || area.isEmpty) return;
    unawaited(movedRowsNotice.markNoticed());
    state.notify(
      NoticeLevel.info,
      'Pull requests and Issues now open from GitHub repository Sources in the Library.',
      openLabel: 'Add repositories…',
      open: () {
        if (!mounted) return;
        unawaited(
          showRepositoryAddDialog(
            context,
            sessions: state,
            workspace: workspace,
            area: area,
            checkGitHub: true,
          ),
        );
      },
    );
  }

  @override
  void dispose() {
    widget.state?.githubProjects.removeListener(_offerRepositories);
    _cards?.dispose();
    widget.workspaces?.shellUnmounted();
    HardwareKeyboard.instance.removeHandler(_liquidTap);
    HardwareKeyboard.instance.removeHandler(_keyDown);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointer);
    _liquidAlone?.cancel();
    widget.workspace?.history.removeListener(_overlaid);
    widget.workspace?.pageHistory.removeListener(_overlaid);
    widget.workspace?.askLiquid = null;
    widget.workspace?.askTide = null;
    _commandCenter.dispose();
    _automations.dispose();
    _filePicker.dispose();
    _projectSearch.dispose();
    _files.dispose();
    widget.workspace?.open.removeListener(_pageOpened);
    _lifecycle.dispose();
    widget.state?.current.removeListener(_threadChanged);
    widget.state?.composerDrafts.removeListener(_composerChanged);
    _bound?.request.removeListener(_requestChanged);
    widget.state?.threadDeleted.removeListener(_threadDeleted);
    unawaited(_archived?.cancel());
    _composerFocus.dispose();
    _rightTab.dispose();
    _floating.dispose();
    _serverTab.dispose();
    _floatingServer.dispose();
    _serverTabs?.dispose();
    _page.dispose();
    _terminals?.dispose();
    _browsers.disposeAll();
    _finding.dispose();
    _card.dispose();
    _cardToggleFocus.dispose();
    if (widget.settings == null) _settings.dispose();
    _focus.dispose();
    for (final (settings, report, outcome) in _hooks) {
      if (settings.report == report) settings.report = null;
      if (settings.saveOutcome == outcome) settings.saveOutcome = null;
    }
    _saveFailure.dispose();
    if (widget.shortcuts == null) _shortcuts.dispose();
    _diffSettings.removeListener(_hideWhitespace);
    if (widget.diffSettings == null) _diffSettings.dispose();
    if (widget.cardSettings == null) _cardSettings.dispose();
    if (widget.layout == null) _layout.dispose();
    super.dispose();
  }

  void _pageOpened() {
    if (widget.workspace?.open.value == null) return;
    _settings.value = null;
    _follow(RailItem.library);
  }

  String _hostName(String? address) =>
      widget.agentHosts?.value.hosts
          .where((host) => host.address == address)
          .firstOrNull
          ?.name ??
      widget.state?.hostNameOf(address) ??
      (address ?? thisMacName);

  void _showSession() {
    _settings.value = null;
    _page.value = null;
    widget.workspace?.open.value = null;
    _follow(RailItem.messages);
  }

  final _page = ValueNotifier<AgentPage?>(null);

  void _showPage(AgentPage page) {
    _settings.value = null;
    _page.value = page;
    _follow(RailItem.messages);
  }

  void _closePage() {
    _page.value = null;
    _focus.requestFocus();
  }

  void _escape(SessionState state) {
    if (state.notice.value != null) {
      state.dismissNotice();
    } else if (state.agents.composing.value) {
      unawaited(state.agents.leaveCompose());
    } else if (_page.value != null) {
      _closePage();
    }
  }

  void _openDiff(DiffScope scope) {
    unawaited(widget.state!.thread.showTurns(scope));
    _showSession();
    _rightTab.value = RightTab.diff;
  }

  ThreadTerminals? _threadTerminals() {
    final session = widget.state?.thread.session;
    if (session == null) return null;
    if (!identical(session, _terminalSession)) {
      _terminals?.dispose();
      _terminals = null;
      _terminalSession = session;
    }
    return _terminals ??= ThreadTerminals(
      session,
      onError: (text) => widget.state?.notify(NoticeLevel.error, text),
    );
  }

  ServerTabs? _threadServerTabs() {
    final session = widget.state?.thread.session;
    if (!identical(session, _serverSession)) {
      _serverTabs?.dispose();
      _serverTabs = null;
      _serverSession = session;
      if (session == null) return null;
      final tabs = ServerTabs(
        session,
        onReveal: _revealServer,
        onError: (text) => widget.state?.notify(NoticeLevel.error, text),
      );
      tabs.addListener(_serverTabsChanged);
      _serverTabs = tabs;
      unawaited(tabs.start());
    }
    return _serverTabs;
  }

  void _serverTabsChanged() {
    final tabs = _serverTabs;
    if (tabs == null) return;
    final shown = _serverTab.value;
    if (_rightTab.value == RightTab.server &&
        (shown == null || tabs.tab(shown) == null)) {
      _floating.value = null;
      _rightTab.value = RightTab.browser;
    }
    final floating = _floatingServer.value;
    if (floating != null && tabs.tab(floating.tab) == null) {
      _floatingServer.value = null;
    }
  }

  void _revealServer(ServerReveal reveal) {
    if (!_chatSettings.value.autoShowFloatingPreview && !reveal.force) return;
    if (reveal.listed) {
      if (reveal.force) _selectServer(reveal.tab);
      return;
    }
    _floatServer(reveal.tab);
  }

  void _selectServer(String tab) {
    _showSession();
    _showServer(tab);
  }

  void _showServer(String tab) {
    final floating = _floatingServer.value;
    if (floating?.tab == tab) _floatingServer.value = null;
    _serverTab.value = tab;
    _rightTab.value = RightTab.server;
  }

  void _floatServer(String tab) {
    final thread = widget.state?.thread.session?.id;
    if (thread == null) return;
    _floating.value = null;
    if (_rightTab.value == RightTab.server && _serverTab.value == tab) {
      _rightTab.value = null;
    }
    _floatingServer.value = (thread: thread, tab: tab);
  }

  Future<void> _moveToServer() async {
    final tabs = _threadServerTabs();
    final thread = widget.state?.thread.session?.id;
    final page = _browserPage();
    final url = page.status.url;
    if (tabs == null || thread == null || url == null) return;
    _showSession();
    final opened = await tabs.open(
      url: url.toString(),
      viewport: page.viewport == null ? null : serverViewport(page.viewport),
    );
    if (opened == null || !mounted) return;
    _showServer(opened.tab);
    _browsers.discard(thread);
  }

  void _moveHere(String tab) {
    final tabs = _serverTabs;
    final server = tabs?.tab(tab);
    final url = Uri.tryParse(server?.url ?? '');
    if (tabs == null || url == null) return;
    _browserPage()
      ..setViewport(deviceViewport(server?.viewport))
      ..openWhenShown(url);
    if (_floatingServer.value?.tab == tab) _floatingServer.value = null;
    _selectRight(RightTab.browser);
    unawaited(tabs.close(tab, failure: serverMoveFailed));
  }

  Widget _rightPanel(
    SessionState state,
    RightTab tab,
    Widget Function(RightTab tab) child,
  ) {
    final tabs = _threadServerTabs();
    return GitStatusBuilder(
      state: state,
      builder: (git) => ListenableBuilder(
        listenable: Listenable.merge([?tabs, _serverTab]),
        builder: (context, _) {
          final gitThread = git.gitThread;
          final shown = shownRightTab(tab, git: gitThread);
          return RightPanel(
            tab: shown,
            git: gitThread,
            onTab: _selectRight,
            servers: [
              for (final server
                  in tabs?.tabs ?? const <BridgeServerBrowserTab>[])
                (id: server.tab, title: serverTabTitle(server)),
            ],
            server: _serverTab.value,
            onServer: _selectServer,
            onCloseServer: (id) => unawaited(tabs?.close(id)),
            child: child(shown),
          );
        },
      ),
    );
  }

  Widget _serverPanel(SessionState state) {
    final session = state.thread.session;
    final id = _serverTab.value;
    final server = id == null ? null : _serverTabs?.tab(id);
    if (session == null || server == null) return const SizedBox.shrink();
    return ServerBrowserTab(
      key: ValueKey(server.tab),
      session: session,
      tab: server,
      onMoveHere: () => _moveHere(server.tab),
      onFloat: () => _floatServer(server.tab),
      onError: (text) => state.notify(NoticeLevel.error, text),
    );
  }

  BrowserPage _browserPage() =>
      _browsers.pageOf(widget.state?.thread.key.thread);

  void _threadDeleted() {
    final id = widget.state?.threadDeleted.value;
    if (id != null) _browsers.discard(id);
  }

  void _threadArchived(String id) {
    if (id != widget.state?.thread.key.thread) _browsers.discard(id);
    setState(() {});
  }

  void _selectRight(RightTab tab) {
    _showSession();
    if (tab == RightTab.browser) _floating.value = null;
    _rightTab.value = tab;
    final terminals = tab == RightTab.terminal ? _threadTerminals() : null;
    if (terminals != null && terminals.terminals.isEmpty) {
      unawaited(terminals.add());
    }
  }

  void _openPullRequest() => _selectRight(RightTab.pullRequest);

  final _files = FilesController();
  final _filePicker = ValueNotifier(false);
  final _projectSearch = ValueNotifier(false);

  void _openFile(String path, {int? line}) {
    _filePicker.value = false;
    _projectSearch.value = false;
    _showSession();
    _files.open(path, line: line);
    _rightTab.value = RightTab.files;
    _focus.requestFocus();
  }

  void _runScript(BridgeProjectScript script) {
    final terminals = _threadTerminals();
    if (terminals == null) return;
    _showSession();
    _rightTab.value = RightTab.terminal;
    if (!terminals.full) unawaited(terminals.add());
    terminals.active?.type(' ${script.command}\r');
  }

  RightTab? get _shownRight {
    final tab = _rightTab.value;
    final state = widget.state;
    return tab == null
        ? null
        : shownRightTab(
            tab,
            git: state != null && state.thread.git.value.gitThread,
          );
  }

  void _toggleRight(RightTab tab) {
    if (_shownRight != tab) return _selectRight(tab);
    _showSession();
    _rightTab.value = null;
    _focus.requestFocus();
  }

  void _openCitation(AssistantCitation cite) => unawaited(
    widget.state?.openSource(cite.threadId, environment: cite.environmentId),
  );

  void _jumpToThread(SessionState state, int index) {
    final threads = sidebarThreads(state);
    if (index >= threads.length) return;
    final listed = threads[index];
    _showSession();
    if (state.thread.session?.id != listed.thread.id ||
        state.thread.address != listed.address) {
      unawaited(
        state.openThread(
          listed.thread.id,
          address: listed.address,
          root: listed.root,
        ),
      );
    }
  }

  void _toggleCard() {
    _showSession();
    _card.toggle();
    if (_card.shown) {
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => _card.focusFirstControl(),
      );
    }
  }

  void _closeCardPopover() {
    _card.closePopover();
    _cardToggleFocus.requestFocus();
  }

  void _newSession() {
    final state = widget.state;
    if (state == null) return;
    unawaited(_chooseThread(state));
  }

  void _newBuiltInThread() {
    final state = widget.state;
    if (state == null) return;
    unawaited(_chooseThread(state, builtIn: true));
  }

  Future<void> _chooseThread(
    SessionState state, {
    bool builtIn = false,
    String? draft,
  }) => pickProject(
    context,
    state,
    choose: (chosen) {
      if (!mounted) return;
      _showSession();
      _composerFocus.requestFocus();
      state.newSession(builtIn: builtIn, start: chosen);
      if (draft != null && draft.isNotEmpty) {
        state.composerDrafts.merge(draftOfThread(state.thread.key), draft);
      }
    },
  );

  Future<void> _askTideNow(SessionState state, String request) async {
    state.newSession(
      builtIn: true,
      start: (address: state.startAddress, root: null),
    );
    final draft = state.thread;
    await state.loadStart();
    await draft.send(request);
  }

  Future<void> _askAgent(
    SessionState state,
    HostAgent hosted,
    String draft,
  ) async {
    _showSession();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _composerFocus.requestFocus();
    });
    await state.openThread(
      hosted.agent.thread,
      address: hosted.address,
      root: hosted.agent.root,
      draft: draft,
    );
  }

  void _newPage() {
    final workspace = widget.workspace!;
    final area =
        workspace.open.value?.area ?? workspace.areas.value.firstOrNull?.id;
    if (area == null) return;
    _settings.value = null;
    unawaited(workspace.newPage(area).catchError((_) {}));
  }

  late final Map<Command, VoidCallback> _actions = {
    if (widget.state case final state?) ...{
      Command.diff: () {
        if (state.thread.git.value.gitThread) _toggleRight(RightTab.diff);
      },
      Command.browser: () => _toggleRight(RightTab.browser),
      Command.terminal: () => _toggleRight(RightTab.terminal),
      Command.usage: () => _showPage(AgentPage.usage),
      Command.filePicker: () => _filePicker.value = !_filePicker.value,
      Command.projectSearch: () => _projectSearch.value = !_projectSearch.value,
      Command.sessionDetails: _toggleCard,
      Command.pinThread: () => unawaited(state.thread.toggleOpenPin()),
      Command.settleThread: () => unawaited(state.thread.toggleOpenSettle()),
      Command.rightPanel: () => _toggleRight(
        state.thread.git.value.gitThread ? RightTab.diff : RightTab.files,
      ),
      Command.findInThread: () {
        if (widget.workspace?.open.value != null) return;
        _showSession();
        _finding.value = true;
      },
      Command.focusInput: () {
        final focused = FocusManager.instance.primaryFocus?.context;
        if (focused != null &&
            Actions.maybeFind<FocusBrowserAddressIntent>(focused) != null) {
          Actions.invoke(focused, const FocusBrowserAddressIntent());
          return;
        }
        _showSession();
        _composerFocus.requestFocus();
      },
      Command.newSession: _newSession,
      Command.newBuiltInThread: _newBuiltInThread,
      Command.dismissNotice: () => _escape(state),
    },
    if (widget.workspace != null) ...{
      Command.newPage: _newPage,
      Command.commandCenter: _toggleCommandCenter,
    },
    Command.settings: _toggleSettings,
    Command.toggleSidebar: _toggleSidebar,
  };

  late var _sidebarShown = _layout.value.sidebar;

  late final _railItems = [
    if (widget.workspace != null) RailItem.library,
    if (widget.state != null) RailItem.messages,
    if (widget.capabilities != null) RailItem.capabilities,
  ];

  late var _rail = _railItems.contains(_layout.value.rail)
      ? _layout.value.rail
      : _railItems.firstOrNull ?? RailItem.messages;

  late var _section = _rail;

  void _pickSection(RailItem item) {
    if (!_railItems.contains(item) ||
        (item == _rail && item == _section && _sidebarShown)) {
      return;
    }
    setState(() {
      _rail = item;
      _section = item;
      _sidebarShown = true;
    });
    _saveLayout();
  }

  void _follow(RailItem item) {
    if (item == _section || !_railItems.contains(item)) return;
    setState(() => _section = item);
  }

  void _toggleSidebar() {
    setState(() => _sidebarShown = !_sidebarShown);
    _saveLayout();
  }

  void _saveLayout() => unawaited(
    _layout.change(LayoutSettings(rail: _rail, sidebar: _sidebarShown)),
  );

  final _commandCenter = ValueNotifier(false);

  void _openCapability(String id) {
    final caps = widget.capabilities;
    if (caps == null) return;
    if (caps.find(id) == null) {
      widget.workspace?.report('This file is no longer in the Capabilities.');
      return;
    }
    caps.select(id);
    _pickSection(RailItem.capabilities);
  }

  List<CommandFind> _skillFinds(String typed) => switch (widget.capabilities) {
    final caps? => skillFinds(
      caps,
      typed,
      open: _openCapability,
      newSkill: () {
        _pickSection(RailItem.capabilities);
        unawaited(newSkillAsked(context, caps));
      },
    ),
    null => const [],
  };

  VoidCallback? _sourceOpener(BridgeInstructionSource source) {
    if (source.origin == BridgeInstructionOrigin.project) {
      return () => _openFile(source.name);
    }
    final tree = widget.capabilities?.tree.value;
    if (source.origin != BridgeInstructionOrigin.everyAgent ||
        tree == null ||
        tree.area != widget.state?.thread.tools.followedWorkspace) {
      return null;
    }
    final entry = tree.instructions
        .where((entry) => entry.name == source.name)
        .firstOrNull;
    return entry == null ? null : () => _openCapability(entry.id);
  }

  List<CommandOpen> _capabilityOpens() {
    final caps = widget.capabilities;
    final tree = caps?.tree.value;
    if (caps == null) return const [];
    CommandOpen open(Object icon, String label, String detail, String id) => (
      id: id,
      icon: icon,
      label: label,
      detail: detail,
      always: false,
      run: () async => _openCapability(id),
    );
    return [
      (
        id: null,
        icon: TumbledGlyph.capabilities,
        label: 'Capabilities',
        detail: null,
        always: true,
        run: () async => _pickSection(RailItem.capabilities),
      ),
      if (tree != null) ...[
        for (final entry in tree.instructions)
          open(LucideIcons.fileText, entry.name, 'Instruction', entry.id),
        for (final skill in tree.skills)
          open(LucideIcons.folder, skill.name, 'Skill', skill.id),
        for (final entry in tree.mcpServers)
          open(
            CapabilityGlyphs.server,
            serverName(entry.name),
            'MCP server',
            entry.id,
          ),
      ],
    ];
  }

  final _automations = ValueNotifier(false);

  void _toggleCommandCenter() {
    if (_commandCenter.value) {
      _commandCenter.value = false;
    } else {
      _showCommandCenter();
    }
  }

  void _showCommandCenter() {
    _commandCenter.value = true;
  }

  void _showAutomations() {
    _automations.value = true;
  }

  Timer? _liquidAlone;

  bool _liquidTap(KeyEvent event) {
    if (widget.workspace == null || !_shortcuts.value.liquidKey) return false;
    if (event.logicalKey != liquidKey) {
      if (event is KeyDownEvent) _liquidAlone?.cancel();
      return false;
    }
    if (event is KeyDownEvent) {
      _liquidAlone?.cancel();
      _liquidAlone = Timer(revealDelay, () {});
    } else if (event is KeyUpEvent && (_liquidAlone?.isActive ?? false)) {
      _liquidAlone?.cancel();
      if (ModalRoute.of(context)?.isCurrent ?? true) {
        _toggleCommandCenter();
      }
    }
    return false;
  }

  bool _keyDown(KeyEvent event) {
    if (event is KeyDownEvent || event is KeyRepeatEvent) {
      _dropPendingPlacements();
    }
    return false;
  }

  void _pointer(PointerEvent event) {
    if (event is PointerDownEvent) _dropPendingPlacements();
  }

  void _dropPendingPlacements() => widget.workspace?.dropPendingPlacements();

  @override
  Widget build(BuildContext context) => Keymap(
    notifier: _shortcuts,
    child: ValueListenableBuilder(
      valueListenable: _shortcuts,
      builder: (context, keys, _) => _build(context, keys),
    ),
  );

  Widget _build(BuildContext context, ShortcutSettings keys) {
    final ws = context.ws;
    final host = widget.state?.startHost;
    return AppMenuBar(
      keys: keys,
      actions: _actions,
      child: ShortcutReveal(
        liquid: keys.liquidKey,
        child: CallbackShortcuts(
          bindings: {
            ...keys.bind(_actions),
            if (widget.workspaces case final workspaces?)
              ...Fixed.switchWorkspace.bind([
                for (var index = 0; index < 9; index++)
                  () => unawaited(workspaces.switchTo(index)),
              ]),
            if (widget.state case final state?)
              ...Fixed.jumpToThread.bind([
                for (var index = 0; index < 9; index++)
                  () => _jumpToThread(state, index),
              ]),
          },
          child: UndoScope(
            state: widget.workspace,
            active: () => _settings.value == null,
            child: FocusScope(
              child: Focus(
                focusNode: _focus,
                autofocus: true,
                skipTraversal: true,
                child: _withSettings(
                  host,
                  _withCommandCenter(
                    Material(
                      key: const Key('window'),
                      color: ws.chrome,
                      child: FocusTraversalGroup(
                        policy: OrderedTraversalPolicy(),
                        child: Stack(
                          children: [
                            Positioned.fill(
                              child: Row(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  FocusTraversalOrder(
                                    order: const NumericFocusOrder(2),
                                    child: FocusTraversalGroup(
                                      child: Rail(
                                        items: _railItems,
                                        selected: _section,
                                        onSelect: _pickSection,
                                        onSettings: _toggleSettings,
                                      ),
                                    ),
                                  ),
                                  if (_sidebarShown)
                                    FocusTraversalOrder(
                                      order: const NumericFocusOrder(3),
                                      child: FocusTraversalGroup(
                                        child: _sidebar(),
                                      ),
                                    ),
                                  Expanded(
                                    child: FocusTraversalOrder(
                                      order: const NumericFocusOrder(4),
                                      child: FocusTraversalGroup(
                                        child: _content(),
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            Positioned.fill(
                              child: FocusTraversalOrder(
                                order: const NumericFocusOrder(1),
                                child: FocusTraversalGroup(
                                  child: Stack(
                                    children: [
                                      const Positioned(
                                        left: 0,
                                        top: 0,
                                        right: 0,
                                        height: WsMetrics.rowHeader,
                                        child: _TitleBar(),
                                      ),
                                      if (widget.workspace != null)
                                        PositionedDirectional(
                                          start: railWidth + WsMetrics.space3,
                                          top: WsMetrics.space3,
                                          child: CommandCenterEntry(
                                            onPressed: _showCommandCenter,
                                          ),
                                        ),
                                      PositionedDirectional(
                                        start: _toggleStart,
                                        top: WsMetrics.space3,
                                        child: SidebarToggle(
                                          shown: _sidebarShown,
                                          onToggle: _toggleSidebar,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _sidebar() => Sidebar(
    section: _section,
    state: widget.state,
    workspace: widget.workspace,
    workspaceProblem: widget.workspaceProblem,
    workspaces: widget.workspaces,
    agentProblem: widget.agentProblem,
    capabilities: switch (widget.capabilities) {
      final caps? => CapabilitiesSidebar(
        caps: caps,
        agents: widget.state?.agents.list.value ?? const [],
      ),
      null => null,
    },
    onPullRequests: widget.state == null
        ? null
        : () => _showPage(AgentPage.pullRequests),
    onIssues: widget.state == null ? null : () => _showPage(AgentPage.issues),
    onUsage: widget.state == null ? null : () => _showPage(AgentPage.usage),
    onWorkflows: widget.state == null
        ? null
        : () => _showPage(AgentPage.workflows),
    onAutomations: widget.workspace == null ? null : _showAutomations,
    onHistory: widget.workspace == null
        ? null
        : () => widget.workspace!.history.value = (
            block: null,
            name: '',
            page: null,
          ),
    onNewSession: _newSession,
    onNewBuiltInThread: _newBuiltInThread,
    onShowSession: _showSession,
    onMove: widget.state == null
        ? null
        : (listed) => unawaited(
            handoffSession(context, widget.state!, listed, nameOf: _hostName),
          ),
  );

  Widget _content() => switch (widget.workspaces?.missing) {
    final missing? => _inCard(
      MissingWorkspace(
        path: missing,
        onChoose: () => unawaited(widget.workspaces!.chooseMissingFile()),
        onStartNew: () => unawaited(widget.workspaces!.create()),
      ),
    ),
    null => ListenableBuilder(
      listenable: Listenable.merge([
        ?widget.workspace?.open,
        ?widget.state?.agents.list,
        ?widget.state?.current,
      ]),
      builder: (context, agent) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(
            child: _inCard(
              _surface(agent),
              bottom: widget.state == null ? WsMetrics.space3 : 0,
            ),
          ),
          if (widget.state case final state?)
            GitStatusBuilder(
              state: state,
              builder: (git) => ListenableBuilder(
                listenable: _rightTab,
                builder: (context, _) => StatusBar(
                  key: ObjectKey(state.thread),
                  state: state,
                  keys: _rightTab.value == RightTab.diff && git.gitThread
                      ? diffKeys()
                      : '',
                ),
              ),
            ),
        ],
      ),
      child: switch (widget.state) {
        final state? => _agentSurface(context, state),
        null => null,
      },
    ),
  };

  Widget _inCard(Widget child, {double bottom = WsMetrics.space3}) => Padding(
    padding: EdgeInsets.fromLTRB(
      WsMetrics.space3,
      WsMetrics.rowHeader,
      WsMetrics.space3,
      bottom,
    ),
    child: Material(
      key: const Key('content card'),
      color: context.ws.card,
      clipBehavior: Clip.antiAlias,
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      child: child,
    ),
  );

  Widget _surface(Widget? agent) {
    final open = widget.workspace?.open.value;
    final caps = widget.capabilities;
    return IndexedStack(
      index: caps != null && _section == RailItem.capabilities
          ? 2
          : open == null
          ? 0
          : 1,
      sizing: StackFit.expand,
      children: [
        agent ?? const SizedBox.shrink(),
        if (open?.table case final table?)
          TablePage(
            key: ValueKey((table, open?.row)),
            state: widget.workspace!,
            table: table,
            row: open?.row,
            rowReveal: open?.rowReveal,
          )
        else if (open?.app case final app?)
          AppPage(
            key: ValueKey((open!.page, app, open.review)),
            state: widget.workspace!,
            agents: widget.state?.agents.list.value ?? const [],
            page: open.page,
            block: app,
            title: open.title,
            review: open.review,
          )
        else if (open?.list case final list?)
          RepositoryListPage(
            key: ValueKey((open!.source, list)),
            state: widget.workspace!,
            open: open,
            session: widget.state!,
            onChangeRepository: () => changeRepositoryOf(
              context,
              sessions: widget.state!,
              workspace: widget.workspace!,
              open: open,
            ),
            onRemoveSource: () =>
                removeRepositorySource(context, widget.workspace!, open),
          )
        else if (open?.source case final source?)
          SourcePage(
            key: ValueKey((source, open!.inside)),
            state: widget.workspace!,
            open: open,
          )
        else if (open != null)
          WorkspacePage(
            key: ValueKey(open.page),
            state: widget.workspace!,
            open: open,
            agents: widget.state?.agents.list.value ?? const [],
          )
        else
          const SizedBox.shrink(),
        if (caps != null)
          CapabilitiesContent(
            caps: caps,
            agents: widget.state?.agents.list.value ?? const [],
          ),
      ],
    );
  }

  Widget _withSettings(HostBackend? host, Widget child) => ListenableBuilder(
    listenable: _settings,
    builder: (context, _) => Stack(
      children: [
        ExcludeFocus(excluding: _settings.value != null, child: child),
        if (_settings.value case final section?)
          Positioned.fill(
            child: SettingsDialog(
              onClose: _toggleSettings,
              child: SettingsPage(
                shortcuts: _shortcuts,
                section: section,
                onSection: (next) => _settings.value = next,
                appearance: widget.appearance,
                cardSettings: _cardSettings,
                onClose: _toggleSettings,
                saveFailure: _saveFailure,
                onDismissSaveFailure: () => _saveFailure.value = null,
                chat: ChatPane(settings: _chatSettings, state: widget.state),
                diffs: DiffsPane(settings: _diffSettings),
                providers: host == null ? null : ProvidersPane(host: host),
                threads: host == null
                    ? null
                    : ThreadsPane(
                        host: host,
                        onSaved: () =>
                            unawaited(widget.state?.readSnoozePresets()),
                      ),
                projects: host == null ? null : ProjectsPane(host: host),
                sourceControl: host == null
                    ? null
                    : SourceControlPane(host: host),
                worktrees: host == null ? null : WorktreesPane(host: host),
                labs: host == null ? null : LabsPane(host: host),
                general: switch (widget.workspace) {
                  final workspace? => WorkspaceGeneralPane(
                    state: workspace,
                    dir: switch (widget.workspaces) {
                      final workspaces? when workspaces.entries.isNotEmpty =>
                        workspaces.entries[workspaces.at].dir,
                      _ => 'Workspace',
                    },
                  ),
                  null => null,
                },
                roles: switch (widget.workspace) {
                  final workspace? => RolesPane(state: workspace),
                  null => null,
                },
                archive: widget.state == null
                    ? null
                    : ArchivedThreadsPane(state: widget.state!),
                agentHosts: widget.agentHosts == null
                    ? null
                    : AgentHostsPane(
                        hosts: widget.agentHosts!,
                        saveOutcome: (failure) =>
                            _saveOutcome(widget.agentHosts!, failure),
                      ),
              ),
            ),
          ),
      ],
    ),
  );

  Widget _withCommandCenter(Widget child) {
    final workspace = widget.workspace;
    if (workspace == null) return child;
    return ListenableBuilder(
      listenable: Listenable.merge([
        _commandCenter,
        _automations,
        workspace.history,
        workspace.pageHistory,
        ?widget.state?.agents.list,
      ]),
      builder: (context, _) => Stack(
        children: [
          child,
          if (workspace.history.value case final shown?)
            Positioned.fill(
              child: HistoryDialog(
                key: ValueKey(shown.block),
                state: workspace,
                agents: widget.state?.agents.list.value ?? const [],
                block: shown,
                onClose: () {
                  workspace.history.value = null;
                  _focus.requestFocus();
                },
              ),
            ),
          if (workspace.pageHistory.value case final page?)
            Positioned.fill(
              child: PageHistoryDialog(
                key: ValueKey(page),
                state: workspace,
                agents: widget.state?.agents.list.value ?? const [],
                page: page,
                onClose: () {
                  workspace.pageHistory.value = null;
                  _focus.requestFocus();
                },
              ),
            ),
          if (_automations.value)
            Positioned.fill(
              child: AutomationsDialog(
                state: workspace,
                onClose: () {
                  _automations.value = false;
                  _focus.requestFocus();
                },
              ),
            ),
          if (_commandCenter.value)
            Positioned.fill(
              child: CommandCenter(
                state: workspace,
                sessions: widget.state,
                onClose: () {
                  _commandCenter.value = false;
                  _focus.requestFocus();
                },
                onNewPage: _newPage,
                onSettings: _toggleSettings,
                onAutomations: _showAutomations,
                actions: _doActions,
                opens: _capabilityOpens,
                finds: _skillFinds,
                threads: () => [
                  if (widget.state case final state?)
                    for (final listed in sidebarThreads(state))
                      (
                        title: listed.thread.title,
                        project: projectName(listed.root),
                        open: () async {
                          _showSession();
                          await state.openThread(
                            listed.thread.id,
                            address: listed.address,
                            root: listed.root,
                          );
                        },
                      ),
                ],
                agents: [
                  if (widget.state case final state?) ...[
                    (
                      name: 'Tide',
                      slug: null,
                      icon: LucideIcons.sparkles,
                      ask: (draft) =>
                          _chooseThread(state, builtIn: true, draft: draft),
                    ),
                    for (final hosted in state.agents.list.value)
                      (
                        name: hosted.title,
                        slug: hosted.name,
                        icon: LucideIcons.bot,
                        ask: (draft) => _askAgent(state, hosted, draft),
                      ),
                  ],
                ],
              ),
            ),
        ],
      ),
    );
  }

  List<CommandAction> _doActions() {
    final state = widget.state;
    if (state == null) return const [];
    final git = state.thread.git.value;
    final status = git.status.value;
    final gitThread = git.gitThread;
    final initialize = gitInitOffer(state, git);
    CommandAction page(IconData icon, String label, AgentPage page) => (
      icon: icon,
      label: label,
      disabled: null,
      run: () async => _showPage(page),
    );
    return [
      if (state.otherGitHosts.any) ...[
        page(
          LucideIcons.gitPullRequest,
          'Pull requests',
          AgentPage.pullRequests,
        ),
        page(LucideIcons.circleDot, 'Issues', AgentPage.issues),
      ],
      page(LucideIcons.gitBranch, 'Workflows', AgentPage.workflows),
      if (gitThread && !state.thread.draft && status?.pullRequest != null)
        (
          icon: LucideIcons.gitPullRequest,
          label: 'Pull request of this thread',
          disabled: null,
          run: () async => _openPullRequest(),
        ),
      if (gitThread && status != null)
        (
          icon: LucideIcons.gitPullRequestArrow,
          label: 'Checkout pull request…',
          disabled: null,
          run: () => showCheckoutPullRequestDialog(context, state, status),
        ),
      if (initialize.offered)
        (
          icon: LucideIcons.gitBranchPlus,
          label: 'Initialize Git',
          disabled: initialize.blocked,
          run: git.initialize,
        ),
    ];
  }

  Widget _agentSurface(BuildContext context, SessionState state) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SessionHeader(
          state: state,
          card: _card,
          toggleFocus: _cardToggleFocus,
          onDetails: _toggleCard,
        ),
        Expanded(
          child: Stack(
            children: [
              Positioned.fill(
                child: ListenableBuilder(
                  listenable: Listenable.merge([
                    _rightTab,
                    state.thread.readingChat,
                    state.open,
                  ]),
                  builder: (context, _) {
                    _threadServerTabs();
                    final tab = _rightTab.value;
                    final input = KeyedSubtree(
                      key: ObjectKey(state.thread),
                      child: ActionArea(
                        state: state,
                        composer: state.composerDrafts.composer,
                        composerFocus: _composerFocus,
                        chatSettings: _chatSettings,
                      ),
                    );
                    return SessionCardArea(
                      state: state,
                      workspace: widget.workspace,
                      sourceOpener: _sourceOpener,
                      settings: _cardSettings,
                      visibility: _card,
                      diffSettings: _diffSettings,
                      viewportWidth: MediaQuery.sizeOf(context).width,
                      onChanges: _openDiff,
                      onRunScript: _runScript,
                      onPullRequest: _openPullRequest,
                      onDismiss: _closeCardPopover,
                      diff: tab == null
                          ? null
                          : _rightPanel(
                              state,
                              tab,
                              (tab) => switch (tab) {
                                RightTab.diff => DiffPanel(
                                  state: state,
                                  settings: _diffSettings,
                                  parse: widget.parseDiff,
                                  onClose: () => _toggleRight(RightTab.diff),
                                ),
                                RightTab.browser => BrowserTab(
                                  page: _browserPage(),
                                  remote: state.thread.address != null,
                                  relay: state.thread.session,
                                  history: _browsers.historyOf(
                                    '${state.thread.address}|${state.thread.root}',
                                  ),
                                  servers: state.thread.servers,
                                  onError: (text) =>
                                      state.notify(NoticeLevel.error, text),
                                  onInfo: (text) =>
                                      state.notify(NoticeLevel.info, text),
                                  onOpenInBrowser: (url) =>
                                      openInBrowser(state, url.toString()),
                                  onAttach: (path) => state.attachPaths.value =
                                      [...state.attachPaths.value, path],
                                  onReveal: (path) => unawaited(
                                    Process.run('open', ['-R', path]),
                                  ),
                                  onFloat: () {
                                    _floatingServer.value = null;
                                    _floating.value = state.thread.session?.id;
                                    _rightTab.value = null;
                                  },
                                  onMoveToServer: state.thread.session == null
                                      ? null
                                      : () => unawaited(_moveToServer()),
                                  onAnnotate: (pick) => state.annotate(
                                    pick.annotation,
                                    send: pick.send,
                                    screenshot: pick.screenshot,
                                  ),
                                ),
                                RightTab.terminal =>
                                  switch (_threadTerminals()) {
                                    final terminals? => TerminalPanel(
                                      terminals: terminals,
                                    ),
                                    null => const SizedBox.shrink(),
                                  },
                                RightTab.pullRequest => PullRequestTab(
                                  state: state,
                                  diffSettings: _diffSettings,
                                ),
                                RightTab.files =>
                                  switch (state.thread.session) {
                                    final session? => FilesPanel(
                                      session: session,
                                      files: _files,
                                      onSaved: (where) => state.notify(
                                        NoticeLevel.info,
                                        'Saved to $where',
                                      ),
                                      onError: (text) =>
                                          state.notify(NoticeLevel.error, text),
                                      local: state.thread.address == null,
                                      localHost: state.hostOf(null),
                                      place: switch (state.thread.address) {
                                        final address? => state.hostLabel?.call(
                                          address,
                                        ),
                                        null => null,
                                      },
                                      preferredEditor: () =>
                                          _cardSettings.value.editor,
                                      onOpened: (text) =>
                                          state.notify(NoticeLevel.info, text),
                                      onAddToChat: _addToChat,
                                    ),
                                    null => const SizedBox.shrink(),
                                  },
                                RightTab.server => _serverPanel(state),
                              },
                            ),
                      child: ChatView(
                        key: ObjectKey(state.thread),
                        state: state,
                        input: input,
                        cards: _cards,
                        finding: _finding,
                        onOpenDiff: (turn) => _openDiff(OneTurn(turn)),
                        chatSettings: _chatSettings,
                        openCode: widget.capabilities == null
                            ? null
                            : _openCapability,
                      ),
                    );
                  },
                ),
              ),
              Positioned(
                top: WsMetrics.space4,
                right: WsMetrics.space4,
                bottom: WsMetrics.space4,
                left: WsMetrics.space4,
                child: ListenableBuilder(
                  listenable: state.statisticsOpen,
                  builder: (context, _) => state.statisticsOpen.value
                      ? Align(
                          alignment: Alignment.topRight,
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: 660),
                            child: StatisticsPanel(
                              state: state,
                              onClose: () => state.statisticsOpen.value = false,
                              onAsk: () {
                                state.statisticsOpen.value = false;
                                _composerFocus.requestFocus();
                              },
                            ),
                          ),
                        )
                      : const SizedBox.shrink(),
                ),
              ),
              Positioned.fill(
                child: ListenableBuilder(
                  listenable: Listenable.merge([
                    _filePicker,
                    _projectSearch,
                    _page,
                  ]),
                  builder: (context, _) => Stack(
                    children: [
                      if (_page.value case final page?)
                        Positioned.fill(
                          child: SidePage(
                            page: page,
                            state: state,
                            onClose: _closePage,
                            onSettings: (section) => _settings.value = section,
                            settings: _settings,
                            diffSettings: _diffSettings,
                          ),
                        ),
                      if (_filePicker.value)
                        Positioned.fill(
                          child: FilePicker(
                            git: state.thread.git.value.backend,
                            onOpen: _openFile,
                            onClose: () => _filePicker.value = false,
                          ),
                        ),
                      if (_projectSearch.value)
                        if (state.thread.session case final session?)
                          Positioned.fill(
                            child: ProjectSearch(
                              session: session,
                              onOpen: (path, line) =>
                                  _openFile(path, line: line),
                              onClose: () => _projectSearch.value = false,
                            ),
                          ),
                    ],
                  ),
                ),
              ),
              ListenableBuilder(
                listenable: Listenable.merge([_floatingServer, state.open]),
                builder: (context, _) {
                  final floating = _floatingServer.value;
                  final session = state.thread.session;
                  if (floating == null ||
                      session == null ||
                      floating.thread != session.id) {
                    return const SizedBox.shrink();
                  }
                  return BrowserMiniPlayer(
                    key: ValueKey(floating.tab),
                    view: ServerFloatingView(
                      session: session,
                      tab: floating.tab,
                    ),
                    onDock: () => _selectServer(floating.tab),
                    onClose: () => _floatingServer.value = null,
                    onError: (text) => state.notify(NoticeLevel.error, text),
                  );
                },
              ),
              ListenableBuilder(
                listenable: Listenable.merge([_floating, state.open]),
                builder: (context, _) {
                  final thread = _floating.value;
                  if (thread == null || thread != state.thread.session?.id) {
                    return const SizedBox.shrink();
                  }
                  final page = _browserPage();
                  if (page.unloadedUrl != null) return const SizedBox.shrink();
                  return BrowserMiniPlayer(
                    page: page,
                    onDock: () => _selectRight(RightTab.browser),
                    onClose: () => _floating.value = null,
                    onError: (text) => state.notify(NoticeLevel.error, text),
                  );
                },
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _TitleBar extends StatelessWidget {
  const _TitleBar();

  static const _window = MethodChannel('liquid/window');

  void _call(String method) =>
      unawaited(_window.invokeMethod<void>(method).catchError((Object _) {}));

  @override
  Widget build(BuildContext context) => GestureDetector(
    behavior: HitTestBehavior.translucent,
    onPanStart: (_) => _call('drag'),
    onDoubleTap: () => _call('doubleClick'),
  );
}
