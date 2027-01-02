import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../print_files.dart';
import '../controls.dart' show LiquidIconButton;
import '../agent_hosts/agent_hosts.dart';
import '../agent_hosts/agent_hosts_pane.dart';
import '../appearance.dart';
import '../capabilities/area_state.dart';
import '../capabilities/area_view.dart';
import '../capabilities/command_finds.dart';
import '../capabilities/dialogs.dart' show newSkillAsked;
import '../capabilities/sidebar.dart';
import '../diff/diff_settings.dart';
import '../diff/diff_view.dart';
import '../settings/spelling_settings.dart';
import '../height_handle.dart';
import '../rust/api/hosts.dart' show savedPairing;
import '../rust/api/moving.dart' show BridgeMovedSince;
import '../rust/api/replica.dart' show BridgeUnopened;
import '../rust/api/thread_tools.dart';
import '../owns.dart';
import '../owned_subtree.dart';
import '../notifications/notification_settings.dart';
import '../session/agents_state.dart';
import '../session/assistant_citation.dart';
import '../session/backend.dart';
import '../session/composer_menu.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../session/update_rows.dart';
import '../session/turn_scope.dart';
import 'local_model_pane.dart';
import '../settings/client_pages.dart';
import '../settings/host_pages.dart';
import '../settings/host_settings_pane.dart' show LiveHost, SettingsPane;
import '../settings/projects_pane.dart';
import '../settings/licenses_section.dart';
import '../settings/providers_pane.dart';
import '../settings/source_control_pane.dart';
import '../settings/worktrees_pane.dart';
import '../settings_file.dart';
import '../settings_page.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/paste_keys.dart';
import '../shortcuts/shortcut_reveal.dart';
import '../shortcuts/shortcut_store.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import '../workspace/automations.dart' show tableName;
import '../workspace/assign_dialogs.dart';
import '../workspace/chat_code.dart';
import '../workspace/command_center.dart';
import '../workspace/history_dialog.dart';
import '../workspace/messages_place.dart';
import '../workspace/fill_dialogs.dart';
import '../workspace/moved_rows.dart' show offerMoveBack;
import '../workspace/open_aside.dart';
import '../workspace/repository_list.dart' show SwitchPartIntent;
import '../workspace/roles.dart';
import '../workspace/row_agents.dart';
import '../workspace/section/section_links.dart' show Links;
import '../workspace/undo_scope.dart';
import '../workspace/unopened_workspace.dart';
import '../workspace/workspace_general.dart';
import '../workspace/workspace_state.dart';
import '../workspace/explorer.dart' show TrashDrop;
import '../workspace/trash_dialog.dart';
import '../confirm.dart';
import '../workspace/workspace_switcher.dart' show shownWorkspace;
import '../workspace/workspaces.dart';
import 'action_area.dart';
import 'automations_dialog.dart';
import 'agent_cards.dart';
import 'archive_pane.dart';
import 'chat_drop.dart';
import 'chat_settings.dart';
import 'chat_view.dart';
import 'citation_text.dart';
import 'command_center_entry.dart';
import 'command_entries.dart';
import 'copy_reference.dart';
import 'conversation_blocks.dart';
import 'editor_links.dart';
import 'end_work.dart';
import 'file_picker.dart';
import 'file_tree.dart';
import 'focus_areas.dart';
import 'files_panel.dart' show UnsavedFile;
import 'git_actions.dart';
import 'handoff_dialog.dart';
import 'layout_settings.dart';
import 'narrow_window.dart';
import 'open_item_page.dart';
import 'panel_close.dart';
import 'panel_tabs.dart';
import 'project_picker.dart';
import 'project_search.dart';
import 'pull_request_actions.dart' show mergeMethodPicks;
import 'rail.dart';
import 'recent_threads.dart';
import 'right_panels.dart';
import 'server_browser_tab.dart' show FocusBrowserAddressIntent;
import 'session_card_area.dart';
import 'session_card_settings.dart';
import 'session_header.dart';
import 'shell_menus.dart';
import 'side_pages.dart';
import 'sidebar.dart';
import 'start_page.dart';
import 'status_bar.dart';
import 'thread_list.dart';
import 'thread_link_opener.dart';
import 'thread_notifications.dart';
import 'tabs/kept_scroll.dart';
import 'tabs/new_tab_page.dart';
import 'tabs/open_tabs.dart';
import 'tabs/tab_place.dart';
import 'tabs/tab_strip.dart';
import 'threads_section.dart';
import 'thread_undo_keys.dart';
import 'title_bar.dart';
import 'update_all_dialog.dart';

class const AgentShell({
  super.key,
  final SessionState? state,
  final WorkspaceState? workspace,
  final String? workspaceProblem,
  final Workspaces? workspaces,
  final String? agentProblem,
  final ShortcutController? shortcuts,
  final DiffSettingsController? diffSettings,
  final ChatSettingsController? chatSettings,
  final NotificationSettingsController? notifications,
  final SessionCardSettingsController? cardSettings,
  final LayoutSettingsController? layout,
  final List<SavedSettings<Object?>> otherSettings = const [],
  final AppearanceController? appearance,
  final AgentHostsController? agentHosts,
  final CapabilitiesState? capabilities,
  final ValueNotifier<SettingsSection?>? settings,
}) extends StatefulWidget {
  void _report(String problem) => state != null
      ? state!.notify(.error, problem)
      : workspace?.report(problem);

  @override
  State<AgentShell> createState() => _AgentShellState();
}

class _AgentShellState() extends State<AgentShell> with Owns {
  late final _tabs = OpenTabs(
    visits: widget.workspaces?.visits,
    session: widget.state,
    workspace: widget.workspace,
  );
  late var _shownTab = _tabs.selected;
  final _keptScroll = KeptScroll();
  final _threadSurface = GlobalKey();
  final _pageSurface = GlobalKey();
  final _stripFocus = FocusNode(
    debugLabel: 'tabs',
    canRequestFocus: false,
    skipTraversal: true,
  );

  final _composerFocus = FocusNode(debugLabel: 'composer');

  late final _panels = switch (widget.state) {
    final state? => RightPanels(
      state: state,
      chatSettings: _chatSettings,
      onShowThread: _showThread,
      showsThread: _threadShows,
    ),
    null => null,
  };
  StreamSubscription<ThreadMove>? _moves;
  final _card = CardVisibility();
  final _cardToggleFocus = FocusNode(debugLabel: 'session card');
  late final _settings =
      widget.settings ?? ValueNotifier<SettingsSection?>(null);
  final _focus = FocusNode(debugLabel: 'shell');
  final _finding = ValueNotifier(false);
  late final _cards = widget.state == null || widget.workspace == null
      ? null
      : AgentCards(
          state: widget.state!,
          workspace: widget.workspace!,
          showsThread: _threadShows,
          openAutomations: _showAutomations,
        );
  late final _areas = FocusAreas(
    shared: {.details: _card.card, .panel: ?_panels?.focus},
    starts: {
      .input: _composerFocus.requestFocus,
      if (_panels case final panels?) .panel: panels.takeFocus,
    },
  );
  late final _recent = switch (widget.state) {
    final state? => RecentThreads(
      state: state,
      showsThread: () => _tabs.showsThread,
      onOpen: _openThread,
    ),
    null => null,
  };

  RowAgents? _rowAgents;

  Future<void> _askManyRows() async {
    final many = _rowAgents!.asking.value;
    if (many == null) return;
    final count = await askManyRows(
      context,
      many,
      (table) => tableName(widget.workspace!, table),
    );
    if (mounted) many.assign(count ?? 0);
  }

  Future<void> _askManyFills() async {
    final many = widget.workspace!.localModel.asking.value;
    if (many == null) return;
    final count = await askManyFills(context, widget.workspace!, many);
    if (mounted) many.answer(count ?? 0);
  }

  void _tellMovedSince(BridgeMovedSince since) {
    if (mounted) offerMoveBack(context, widget.workspace!, since);
  }

  bool _threadShows() =>
      _tabs.showsThread &&
      !_overTabs &&
      _settings.value == null &&
      _page.value == null;

  late final _conversations = switch (widget.state) {
    final state? => ConversationBlocks(
      main: state,
      cards: _cards,
      chatSettings: _chatSettings,
      openCode: widget.capabilities == null ? null : _openCapability,
      onDiff: (turn) => _openDiff(OneTurn(turn)),
      onHosts: () => _settings.value = .agentHosts,
      onRun: (command) => _panels?.runCommand(command),
      onTerminal: (id) => _panels?.openTerminal(id),
      diffSettings: _diffSettings,
    ),
    null => null,
  };
  late final _shortcuts = widget.shortcuts ?? ShortcutController();
  late final _diffSettings = widget.diffSettings ?? DiffSettingsController();
  late final _chatSettings = widget.chatSettings ?? ChatSettingsController();
  late final _cardSettings =
      widget.cardSettings ?? SessionCardSettingsController();
  late final _layout = widget.layout ?? LayoutSettingsController();

  late final _saved = <SavedSettings<Object?>?>[
    _shortcuts,
    _diffSettings,
    _chatSettings,
    widget.notifications,
    _cardSettings,
    _layout,
    widget.appearance,
    ...widget.otherSettings,
  ];

  ThreadNotifications? _notifications;
  ThreadLinkOpener? _links;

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
    onInactive: () {
      _recent?.cancel();
      _dropPendingPlacements();
    },
    onHide: _dropPendingPlacements,
    onExitRequested: () async {
      if (!(await widget.workspace?.mayClose(_quit) ?? true)) return .cancel;
      final names = widget.state?.finish();
      if (await _editsUnsaved()) return .cancel;
      await names?.timeout(quitWait, onTimeout: () {});
      if (!(widget.state?.mayLeaveDrafts(_quit, leaveUnsavedLabel) ?? true)) {
        return .cancel;
      }
      await widget.state?.dispose(finished: true);
      await widget.workspace?.drain();
      await widget.workspace?.dispose();
      await PrintFiles.current?.clear().catchError((Object _) {});
      return .exit;
    },
  );

  static void _quit() =>
      unawaited(ServicesBinding.instance.exitApplication(.cancelable));

  Set<UnsavedFile> _toldUnsaved = const {};

  Future<bool> _mayCloseFiles([bool Function(ThreadKey)? closing]) async {
    final edits = await _panels?.saveEdits(quitWait, closing) ?? const {};
    if (!mounted) return false;
    if (edits.isEmpty) return true;
    return confirmDanger(
      context,
      title: 'Leave without saving file edits?',
      text: {for (final edit in edits) edit.path}.join(', '),
      action: leaveUnsavedLabel,
      cancelFirst: true,
    );
  }

  Future<bool> _editsUnsaved() async {
    final unsaved = await _panels?.saveEdits(quitWait) ?? const {};
    if (unsaved.every(
      (file) => file.text != null && _toldUnsaved.contains(file),
    )) {
      return false;
    }
    _toldUnsaved = unsaved;
    final files = {for (final file in unsaved) file.path};
    widget.state?.notify(
      .error,
      '${files.join(', ')} ${files.length == 1 ? 'is' : 'are'} not saved. '
      'Quit again to leave without the last edits.',
    );
    return true;
  }

  @override
  void initState() {
    super.initState();
    widget.workspaces?.shellMounted(_mayCloseFiles);
    listen(_tabs, _tabsChanged);
    _areas;
    _recent?.visited();
    _tabs.onLeave = _leaveTab;
    _restoreScroll(_shownTab);
    Links.unopened = _linkUnopened;
    HardwareKeyboard.instance.addHandler(_keyDown);
    FocusManager.instance.addEarlyKeyEventHandler(_tabKeys);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pointer);
    for (final (overlay, _) in _overlays) {
      if (overlay != _page) listen(overlay, _overlaid);
    }
    _lifecycle;
    mergeMethodPicks.kept = _chatSettings;
    if (widget.capabilities case final caps?) {
      caps.show = () {
        _settings.value = null;
        _follow(.capabilities);
      };
      unawaited(caps.load());
      listen(caps.selected, _uncover);
    }
    listen(_diffSettings, _hideWhitespace);
    _hideWhitespace();
    widget.workspace?.showAutomation = _showAutomations;
    listen(widget.workspace?.localModel.asking, _askManyFills);
    widget.workspace?.movedSince = _tellMovedSince;
    if (widget.state case final state?) {
      listen(
        .merge([
          widget.workspace?.edits,
          widget.workspace?.open,
          _settings,
          _page,
        ]),
        _leaveRestore,
      );
      listen(widget.workspaces, () {
        if (widget.workspaces!.switching) _leaveRestore();
      });
      state.mayCloseFiles = _mayCloseFiles;
      state.hostLabel = _hostName;
      state.openProvider = _showProviders;
      if (widget.workspace case final workspace?) {
        workspace.rowAgents = _rowAgents = RowAgents(
          workspace,
          state,
          savedHosts: () => widget.agentHosts?.addresses ?? state.hostAddresses,
          pairingAt: (address) => savedPairing(address: address),
        )..announce = (news) => announce(context, news);
        listen(_rowAgents!.asking, _askManyRows);
      }
      state
        ..showThread = _showAside
        ..revealThread = _reveal;
      listen(state.taskAsked, () {
        if (state.taskAsked.value != null) {
          _showAutomations();
        }
      });
      listen(state.findAsked, () {
        if (state.findAsked.value != null) _findInThread();
      });
      if (widget.notifications case final settings?) {
        _notifications = ThreadNotifications(
          state,
          settings,
          announce: (title) => announce(context, title),
          shown: .merge([state.open, _tabs, _settings, _page]),
          isShown: (listed) =>
              _threadShows() && state.isOpenThread(listed) ||
              _settings.value == null && _conversations!.shows(listed),
          onOpen: (listed) => _tabs.aside(() => _openThread(listed)),
        );
      }
      _links = ThreadLinkOpener(
        state,
        expected: () => {
          null,
          ...state.hostAddresses,
          ...?widget.agentHosts?.value.hosts.map((host) => host.address),
        },
        onOpen: (listed) {
          final stays = state.isOpenThread(listed) && _threadShows();
          _tabs.aside(() => _openThread(listed));
          if (!stays && _onTop) _focus.requestFocus();
        },
      );
      listen(state.current, _closeOtherFind);
      state.composerDrafts.createWith(
        (value) => CitationText.fromValue(value, onOpen: _openCitation),
      );
      listen(state.composerDrafts, _composerChanged);
      _moves = state.threadMoves.listen((move) {
        if (move.to == null) setState(() {});
      });
      unawaited(state.loadStart());
    }
    listen(widget.workspace?.open, _pageOpened);
    widget.workspace?.notify = widget.state?.notify;
    widget.workspace?.withdrawUndo = (undo) {
      final state = widget.state;
      if (state == null) return;
      for (final notice in state.notices.value) {
        if (notice.undo == undo) state.withdraw(notice);
      }
    };
    final askState = widget.state;
    widget.workspace?.askLiquid = askState == null
        ? null
        : (draft) =>
              unawaited(_chooseThread(askState, builtIn: true, draft: draft));
    widget.workspace?.agentAnswers = () =>
        askState?.answers(askState.startAddress) ?? false;
    widget.workspace?.askTide = askState == null
        ? null
        : (request) => _askTideNow(askState, request);
    for (final settings in _saved.nonNulls) {
      final report = widget._report;
      void outcome(String? failure) => _saveOutcome(settings, failure);
      settings.report = report;
      settings.saveOutcome = outcome;
      _hooks.add((settings, report, outcome));
    }
  }

  void _saveOutcome(Object settings, String? failure) {
    if (failure != null) {
      _saveFailure.value = (settings: settings, text: failure);
    } else if (_saveFailure.value?.settings == settings) {
      _saveFailure.value = null;
    }
  }

  void _overlaid() {
    if (_overlaying.any((overlay) => overlay.$1 != _page)) {
      _uncover();
      _settings.value = null;
    }
  }

  void _toggleSettings() {
    _settings.value = _settings.value == null ? _firstSection : null;
    if (_settings.value != null) return;
    if (_sidebarOver) return afterBuild(() => _areas.enter(.sidebar));
    if (_panelOver && _panels?.tabs.shown == true && _threadShows()) {
      return _panels!.takeFocus();
    }
    _focus.requestFocus();
  }

  SettingsSection get _firstSection =>
      widget.appearance != null ? .appearance : .shortcuts;

  void _composerChanged() => setState(() {});

  void _findInThread() {
    if (_panelOver) _panels?.hide();
    _finding.value = true;
  }

  void _closeOtherFind() {
    final state = widget.state!;
    if (state.findAsked.value?.thread != state.thread.key) {
      _finding.value = false;
    }
  }

  void _addToChat(String mention) {
    final drafts = widget.state!.composerDrafts;
    final text = withMention(drafts.composer.text, mention);
    drafts.write(textAtEnd(text));
    _focusComposer();
  }

  void _hideWhitespace() => widget.state?.thread.diff.hideWhitespace.value =
      _diffSettings.value.hideWhitespace;

  @override
  void dispose() {
    _conversations?.dispose();
    if (widget.state?.showThread == _showAside) {
      widget.state?.showThread = null;
      widget.state?.revealThread = null;
    }
    _cards?.dispose();
    if (widget.workspace case final workspace?
        when workspace.showAutomation == _showAutomations) {
      workspace
        ..rowAgents = null
        ..showAutomation = null
        ..movedSince = null;
    }
    _rowAgents?.dispose();
    _notifications?.dispose();
    _links?.dispose();
    widget.workspaces?.shellUnmounted(_mayCloseFiles);
    if (Links.unopened == _linkUnopened) Links.unopened = null;
    HardwareKeyboard.instance.removeHandler(_keyDown);
    FocusManager.instance.removeEarlyKeyEventHandler(_tabKeys);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointer);
    widget.workspace?.askLiquid = null;
    widget.workspace?.agentAnswers = () => false;
    widget.workspace?.askTide = null;
    _commandCenter.dispose();
    _automations.dispose();
    _filePicker.dispose();
    _projectSearch.dispose();
    _lifecycle.dispose();
    unawaited(_moves?.cancel());
    _composerFocus.dispose();
    _page.dispose();
    _lists.dispose();
    _stripFocus.dispose();
    _keptScroll.stop();
    _recent?.dispose();
    _areas.dispose();
    if (widget.state?.mayCloseFiles == _mayCloseFiles) {
      widget.state?.mayCloseFiles = null;
    }
    _panels?.dispose();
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
    super.dispose();
    _tabs.dispose();
    if (widget.diffSettings == null) _diffSettings.dispose();
    if (widget.cardSettings == null) _cardSettings.dispose();
    if (widget.layout == null) _layout.dispose();
  }

  void _pageOpened() {
    if (widget.workspace?.open.value == null) return;
    _uncover();
    _settings.value = null;
    _follow(.library);
  }

  String _hostName(String? address) =>
      widget.agentHosts?.value.hosts
          .where((host) => host.address == address)
          .firstOrNull
          ?.name ??
      widget.state?.hostNameOf(address) ??
      (address ?? thisMacName);

  void _showSession() {
    _uncover();
    _settings.value = null;
    _page.value = null;
    widget.workspace?.open.value = null;
    _tabs.arrive();
    _follow(.messages);
  }

  void _showAside() => _tabs.aside(_showSession);

  void _reveal() => _tabs.showsThread ? _showThread() : _showAside();

  void _showThread() {
    _uncover();
    _settings.value = null;
    _page.value = null;
    _tabs.showThread();
    _follow(.messages);
  }

  void _tabsChanged() {
    _recent?.visited();
    final tab = _tabs.selected;
    if (identical(tab, _shownTab)) return;
    _shownTab = tab;
    _uncover();
    _page.value = null;
    _followTab();
    _restoreScroll(tab);
  }

  void _restoreScroll(OpenTab tab) {
    final thread = tab.place is ThreadPlace;
    final asked = thread ? null : widget.workspace?.reveal.value;
    if (tab.scroll case final place? when asked == null) {
      _keptScroll.restore(
        place,
        () => (thread ? _threadSurface : _pageSurface).currentContext,
        fromEnd: thread,
      );
    } else {
      _keptScroll.stop();
    }
  }

  void _leaveRestore() => widget.state?.workspaceRestore.value = null;

  void _leaveTab() {
    _leaveRestore();
    if (_keptScroll.busy) return;
    final thread = _tabs.showsThread;
    _tabs.selected.scroll = KeptScroll.of(
      (thread ? _threadSurface : _pageSurface).currentContext,
      fromEnd: thread,
    );
  }

  void _followTab() {
    switch (_tabs.selected.place) {
      case PagePlace():
        _follow(.library);
      case ThreadPlace():
        _follow(.messages);
      case NewPlace():
        if (_overTabs) {
          _follow(_unopened == null ? _railItems.first : .messages);
        }
    }
  }

  bool get _onTop => ModalRoute.of(context)?.isCurrent ?? true;

  void _onTabs(VoidCallback change) {
    if (!_onTop) return;
    _uncover();
    _settings.value = null;
    _page.value = null;
    change();
    _followTab();
    if (!_stripFocus.hasFocus) _focus.requestFocus();
  }

  void _selectTab(OpenTab tab) => _onTabs(() => _tabs.select(tab));

  void _closeTab(OpenTab tab) => _onTabs(() {
    if (!_tabs.close(tab)) TitleBar.closeWindow();
  });

  void _closeShown() {
    if (!_onTop) return;
    if (_settings.value != null) return _toggleSettings();
    if (_sidebarOver) return _dismissSidebar();
    if (_overlaying.firstOrNull case (final overlay, final closed)?) {
      return _closeOverlay(overlay, closed);
    }
    if (_overTabs) return _onTabs(() {});
    if (_panels case final panels? when _tabs.showsThread) {
      if (panels.tabs.shown && panels.focus.hasFocus) return _closePanelTab();
    }
    _closeTab(_tabs.selected);
  }

  void _closePanelTab() {
    final panels = _panels!;
    switch (panels.active) {
      case null:
        _hidePanel();
      case TerminalPanelTab(:final active):
        _closeTerminal(active);
      case final tab:
        final picked = panels.picked.value;
        _closePanelTabs(picked.contains(tab.id) ? [...picked] : [tab.id]);
    }
  }

  void _hidePanel() {
    _panels!.hide();
    _focusComposer();
  }

  void _focusComposer() {
    final tabs = _panels?.tabs;
    if (tabs != null && tabs.maximized) tabs.maximize(false);
    if (tabs != null && tabs.shown && _panelOver) tabs.hide();
    afterBuild(
      () => (_composerFocus.context == null ? _focus : _composerFocus)
          .requestFocus(),
    );
    WidgetsBinding.instance.scheduleFrame();
  }

  void _closePanelTabs(List<String> ids) =>
      closePanelTabs(context, _panels!, ids, onClosed: _followPanel);

  void _closeTerminal(String id) =>
      closePanelTerminal(context, _panels!, id, onClosed: _followPanel);

  void _followPanel() =>
      _panels!.tabs.shown ? _panels.takeFocus() : _focusComposer();

  late final _overlays = <(ValueNotifier<Object?>, Object?)>[
    (_commandCenter, false),
    (_automations, false),
    (_filePicker, false),
    (_projectSearch, false),
    (_page, null),
    if (widget.workspace case final workspace?) ...[(workspace.history, null)],
  ];

  Iterable<(ValueNotifier<Object?>, Object?)> get _overlaying =>
      _overlays.where((overlay) => overlay.$1.value != overlay.$2);

  void _stepThread(SessionState state, int by) {
    final threads = sidebarThreads(state);
    if (threads.isEmpty) return;
    final at = threads.indexWhere(state.isOpenThread);
    _openThread(threads[((at < 0 && by < 0 ? 0 : at) + by) % threads.length]);
  }

  late final _findPage = Fixed.findInDocument
      .bind([() => widget.workspace?.currentPage.value?.find.start()])
      .entries
      .single;

  KeyEventResult _tabKeys(KeyEvent event) {
    if (_settings.value != null || !_onTop) {
      return .ignored;
    }
    final recent = _recent;
    final stepping = recent != null && recent.stepping;
    final overlaid = _sidebarOver || _overlaying.isNotEmpty;
    final keys = _shortcuts.value;
    for (final MapEntry(:key, :value) in {
      if (!stepping)
        ...Fixed.nextOrPreviousTab.bind([
          _actions[Command.nextTab]!,
          _actions[Command.previousTab]!,
        ]),
      if (!stepping)
        ...keys.bind({
          .nextTab: _actions[Command.nextTab]!,
          .previousTab: _actions[Command.previousTab]!,
        }),
      if (!stepping && !overlaid)
        ...keys.bind({
          .nextArea: _actions[Command.nextArea]!,
          .previousArea: _actions[Command.previousArea]!,
          .openInEditor: ?_actions[Command.openInEditor],
        }),
      if (recent != null && !overlaid)
        ...keys.bind({
          .nextRecentThread: () => _stepRecent(1),
          .previousRecentThread: () => _stepRecent(-1),
        }),
    }.entries) {
      if (key.accepts(event, .instance)) {
        value();
        return .handled;
      }
    }
    if (!stepping) return .ignored;
    recent.key(event);
    return .handled;
  }

  void _stepRecent(int by) =>
      _recent?.step(by, held: HardwareKeyboard.instance.isControlPressed);

  void _openInEditor() {
    final panels = _panels!;
    final path = switch (panels.active) {
      FilePanelTab(:final path) when panels.tabs.shown => path,
      _ => null,
    };
    if (!_tabs.showsThread) return;
    unawaited(
      openInFavorite(widget.state!, _cardSettings.value.editor, path: path),
    );
  }

  void _stepTurn(int by) {
    if (_tabs.showsThread) widget.state!.stepChat.value = by;
  }

  final _page = ValueNotifier<AgentPage?>(null);
  final _sidePage = GlobalKey();
  final _lists = MessagesLists();

  void _showPage(AgentPage page) {
    _showThread();
    _page.value = page;
  }

  void _closePage() => _closeOverlay(_page, null);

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
    _panels!.show(.diff);
  }

  CopyReference? get _copies => switch (widget.state) {
    final state? when _tabs.showsThread => copyReference(state, _panels),
    final state? => threadReference(state),
    null => null,
  };

  void _openPullRequest() => _panels!.show(.pullRequest);

  final _filePicker = ValueNotifier(false);
  final _projectSearch = ValueNotifier(false);

  void _openFile(String path, {int? line}) {
    _filePicker.value = false;
    _projectSearch.value = false;
    _panels!.openFile(path, line: line);
  }

  void _toggleSurface(PanelKind kind) {
    final panels = _panels!;
    if (!panels.shows(kind)) return panels.show(kind);
    _showThread();
    _hidePanel();
  }

  void _togglePanel() {
    _showThread();
    if (_panels!.tabs.shown) return _hidePanel();
    _panels.tabs.show();
    _panels.takeFocus();
  }

  void _maximizePanel() {
    _showThread();
    final panels = _panels!;
    panels.tabs.maximize(!panels.tabs.maximized);
    panels.takeFocus();
  }

  void _addPanelSurface() {
    _showThread();
    final panels = _panels!;
    panels.tabs.show();
    afterBuild(() => panels.adding.value++);
  }

  void _openCitation(AssistantCitation cite) => unawaited(
    widget.state?.openSource(cite.threadId, environment: cite.environmentId),
  );

  void _jumpToThread(SessionState state, int index) {
    final drafts = state.unsentDrafts;
    if (index < drafts.length) {
      state.openDraft(drafts[index].draft);
      return _showSession();
    }
    final threads = sidebarThreads(state);
    final at = index - drafts.length;
    if (at < threads.length) _openThread(threads[at]);
  }

  void _openThread(HostThread listed) {
    final state = widget.state!;
    _showSession();
    if (!state.isOpenThread(listed) || state.thread.openFailed.value) {
      unawaited(state.openListed(listed));
    }
  }

  void _toggleMenu(ComposerMenu menu) {
    _showThread();
    if (!_tabs.showsThread) return;
    widget.state!.composerMenu
      ..value = menu
      ..value = null;
  }

  void _toggleCard() {
    _showThread();
    if (_panelOver) _panels?.hide();
    _card.toggle();
    if (_card.shown) {
      afterBuild(_card.focusFirstControl);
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
    choose: (chosen) =>
        _startThread(state, chosen, builtIn: builtIn, draft: draft),
  );

  void _startThread(
    SessionState state,
    ProjectChoice chosen, {
    bool builtIn = false,
    String? draft,
  }) {
    if (!mounted) return;
    _showSession();
    state.newSession(
      builtIn: builtIn,
      start: (address: chosen.address, root: chosen.root),
      environment: chosen.environment,
    );
    _focusComposer();
    if (draft != null && draft.isNotEmpty) {
      state.composerDrafts.merge(draftOfThread(state.thread.key), draft);
    }
  }

  void _addProject(SessionState state) {
    final environment = state.environmentOf(null);
    unawaited(
      addProjectFolder(
        state,
        (root) => _startThread(state, (
          address: null,
          environment: environment,
          root: root,
        )),
      ),
    );
  }

  Future<void> _askTideNow(SessionState state, String request) async {
    _tabs.aside(() {
      _showSession();
      state.newSession(builtIn: true, start: (address: null, root: null));
    });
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
    afterBuild(_composerFocus.requestFocus);
    await state.openThread(
      hosted.agent.thread,
      host: hosted.host,
      address: hosted.address,
      root: hosted.agent.root,
      draft: draft,
    );
  }

  void _newPage() {
    final workspace = widget.workspace!;
    final area = workspace.shownArea;
    if (area == null) return;
    _settings.value = null;
    workspace.newPage(area);
  }

  Widget _withThreadUndo(Widget child) => switch (widget.state) {
    final state? => ThreadUndoKeys(
      undo: state.threadUndo,
      paged: () => widget.workspace?.open.value != null,
      edits: widget.workspace?.edits,
      child: child,
    ),
    null => child,
  };

  late final Map<Command, VoidCallback> _actions = {
    if (widget.state case final state?) ...{
      .diff: () {
        if (state.thread.diffAvailable) _toggleSurface(.diff);
      },
      .browser: () => _toggleSurface(.browser),
      .terminal: () => _toggleSurface(.terminal),
      .usage: () => _showPage(.usage),
      .filePicker: () => _filePicker.value = !_filePicker.value,
      .projectSearch: () => _projectSearch.value = !_projectSearch.value,
      .sessionDetails: _toggleCard,
      .pinThread: () => unawaited(state.thread.toggleOpenPin()),
      .settleThread: () => unawaited(state.thread.toggleOpenSettle()),
      .copyReference: () {
        if (!_tabs.showsThread) return;
        if (copyReference(state, _panels) case final reference?) {
          unawaited(copyAndTell(state, reference));
        }
      },
      .toggleRead: () {
        if (_tabs.showsThread) unawaited(state.thread.toggleOpenRead());
      },
      .previousTurn: () => _stepTurn(-1),
      .nextTurn: () => _stepTurn(1),
      .openInEditor: _openInEditor,
      .rightPanel: _togglePanel,
      .maximizePanel: _maximizePanel,
      .addPanelSurface: _addPanelSurface,
      .findInThread: () {
        if (!_tabs.showsThread) return;
        _showThread();
        _findInThread();
      },
      .focusInput: () {
        final focused = FocusManager.instance.primaryFocus?.context;
        if (focused != null &&
            Actions.maybeFind<FocusBrowserAddressIntent>(focused) != null) {
          Actions.invoke(focused, const FocusBrowserAddressIntent());
          return;
        }
        _showThread();
        _focusComposer();
      },
      for (final MapEntry(key: command, value: menu)
          in composerMenuCommands.entries)
        command: () => _toggleMenu(menu),
      .newSession: _newSession,
      .previousThread: () => _stepThread(state, -1),
      .nextThread: () => _stepThread(state, 1),
      .newBuiltInThread: _newBuiltInThread,
      .dismissNotice: () => _escape(state),
    },
    if (widget.workspace != null) ...{
      .newPage: _newPage,
      .outline: () => widget.workspace!.currentPage.value?.outline.toggle(),
      .commandCenter: _toggleCommandCenter,
    },
    .newTab: () => _onTabs(_tabs.openNew),
    .closeTab: _closeShown,
    .reopenTab: () => _onTabs(_tabs.reopen),
    .goBack: () => _onTabs(() => _tabs.go(-1)),
    .goForward: () => _onTabs(() => _tabs.go(1)),
    .nextArea: () {
      final focused = FocusManager.instance.primaryFocus?.context;
      if (focused == null ||
          Actions.maybeFind<SwitchPartIntent>(focused) == null) {
        return _areas.move(1);
      }
      Actions.invoke(focused, const SwitchPartIntent());
    },
    .previousArea: () => _areas.move(-1),
    .nextTab: () => _onTabs(() => _tabs.step(1)),
    .previousTab: () => _onTabs(() => _tabs.step(-1)),
    .settings: _toggleSettings,
    .toggleSidebar: _toggleSidebar,
  };

  late double _width = _layout.value.width;
  late var _sidebarShown = _layout.value.sidebar;
  var _sidebarOver = false;
  var _narrow = false;
  var _panelOver = false;
  FocusNode? _beforeSidebar;

  bool get _sidebarVisible => _narrow ? _sidebarOver : _sidebarShown;

  void _uncover() {
    if (_sidebarOver) _showSidebar(false, giveBack: false);
  }

  void _dismissSidebar() => _showSidebar(false);

  void _showSidebar(bool shown, {bool giveBack = true}) {
    if (shown) _beforeSidebar = FocusManager.instance.primaryFocus;
    setState(() => _narrow ? _sidebarOver = shown : _sidebarShown = shown);
    _saveLayout();
    if (!_narrow) return;
    afterBuild(() {
      if (shown) return _areas.enter(.sidebar);
      final focused = FocusManager.instance.primaryFocus;
      if (!giveBack && focused?.context != null && focused is! FocusScopeNode) {
        return;
      }
      final before = _beforeSidebar;
      (before?.context == null ? _focus : before!).requestFocus();
    });
  }

  late final _railItems = [
    if (widget.workspace != null || _unopened != null) RailItem.library,
    if (widget.state != null) RailItem.messages,
    if (widget.capabilities != null) RailItem.capabilities,
  ];

  late var _rail = _railItems.contains(_layout.value.rail)
      ? _layout.value.rail
      : _railItems.firstOrNull ?? RailItem.messages;

  late var _section = _rail;

  BridgeUnopened? get _unopened => widget.workspaces?.unopened;

  bool get _overTabs =>
      _section == RailItem.capabilities ||
      (_section == RailItem.library && _unopened != null);

  void _showUnopened() {
    _settings.value = null;
    _page.value = null;
    _follow(.library);
  }

  void _linkUnopened(String url) {
    final problem = 'No program on this device could open $url';
    widget._report(problem);
  }

  void _pickSection(RailItem item) {
    if (!_railItems.contains(item) ||
        (item == _rail && item == _section && _sidebarVisible)) {
      return;
    }
    setState(() {
      _rail = item;
      _section = item;
    });
    _sidebarVisible ? _saveLayout() : _showSidebar(true);
  }

  void _follow(RailItem item) {
    if (item == _section || !_railItems.contains(item)) return;
    setState(() => _section = item);
  }

  void _toggleSidebar() {
    if (_narrow && _settings.value != null) return;
    _showSidebar(!_sidebarVisible);
  }

  void _saveLayout() => unawaited(
    _layout.change(
      LayoutSettings(rail: _rail, sidebar: _sidebarShown, width: _width),
    ),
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
    _pickSection(.capabilities);
  }

  List<CommandItem> _skillFinds(String typed) => switch (widget.capabilities) {
    final caps? => skillFinds(
      caps,
      typed,
      open: _openCapability,
      newSkill: () {
        _pickSection(.capabilities);
        unawaited(newSkillAsked(context, caps));
      },
    ),
    null => const [],
  };

  VoidCallback? _sourceOpener(BridgeInstructionSource source) {
    if (source.origin == .project) {
      return () => _openFile(source.name);
    }
    final tree = widget.capabilities?.tree.value;
    if (source.origin != .everyAgent ||
        tree == null ||
        tree.area != widget.state?.thread.tools.followedWorkspace) {
      return null;
    }
    final entry = tree.instructions
        .where((entry) => entry.name == source.name)
        .firstOrNull;
    return entry == null ? null : () => _openCapability(entry.id);
  }

  final _automations = ValueNotifier(false);

  void _toggleCommandCenter() {
    _commandCenter.value = !_commandCenter.value;
    if (_commandCenter.value) protectSearchOrigin();
  }

  void _showCommandCenter() => _commandCenter.value = true;

  String? _firstAutomation;

  void _showAutomations([String? first]) {
    _firstAutomation = first;
    _automations.value = true;
  }

  Widget _automationList() => Positioned.fill(
    child: AutomationsDialog(
      workspace: widget.workspace,
      state: widget.state,
      cards: _cards,
      first: _firstAutomation,
      onHosts: () {
        _closeOverlay(_automations, false);
        _settings.value = .agentHosts;
      },
      onClose: () => _closeOverlay(_automations, false),
    ),
  );

  bool _keyDown(KeyEvent event) {
    if (event is KeyDownEvent || event is KeyRepeatEvent) {
      final continuing =
          widget.workspace?.currentPage.value?.pendingPaste != null &&
          (isPaste(event) ||
              const [
                LogicalKeyboardKey.metaLeft,
                LogicalKeyboardKey.metaRight,
                LogicalKeyboardKey.controlLeft,
                LogicalKeyboardKey.controlRight,
              ].contains(event.logicalKey));
      if (!continuing) _dropPendingPlacements();
      _keptScroll.stop();
    }
    return false;
  }

  void _pointer(PointerEvent event) {
    if (event is PointerDownEvent) {
      if (!(_recent?.listed ?? true)) _recent!.cancel();
      _dropPendingPlacements();
    }
    if (event is PointerSignalEvent || event is PointerPanZoomStartEvent) {
      _keptScroll.stop();
    }
  }

  void _dropPendingPlacements() => widget.workspace?.dropPendingPlacements();

  @override
  Widget build(BuildContext context) {
    Widget? shell;
    return LayoutBuilder(
      builder: (context, box) {
        final narrow = box.maxWidth < sidebarBesideFrom;
        final panelOver = box.maxWidth < panelBesideFrom;
        if (shell != null && narrow == _narrow && panelOver == _panelOver) {
          return shell!;
        }
        _narrow = narrow;
        _panelOver = panelOver;
        if (!_narrow) _sidebarOver = false;
        return shell = Keymap(
          notifier: _shortcuts,
          child: ValueListenableBuilder(
            valueListenable: _shortcuts,
            builder: (context, keys, _) => _build(context, keys),
          ),
        );
      },
    );
  }

  Widget _build(BuildContext context, ShortcutSettings keys) {
    final ws = context.ws;
    final entryWidth = _narrow
        ? WsMetrics.sizeButton
        : _width -
              WsMetrics.space1 -
              WsMetrics.space2 -
              WsMetrics.sizeButton -
              WsMetrics.space4;
    final toggleStart =
        railWidth + WsMetrics.space1 + entryWidth + WsMetrics.space2;
    return AppMenuBar(
      keys: keys,
      actions: _actions,
      child: ShortcutReveal(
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
            child: _withThreadUndo(
              FocusScope(
                child: Focus(
                  focusNode: _focus,
                  onKeyEvent: (_, event) {
                    if (!_findPage.key.accepts(event, .instance) ||
                        _tabs.selected.place is! PagePlace ||
                        _settings.value != null ||
                        _overTabs ||
                        _overlaying.isNotEmpty) {
                      return .ignored;
                    }
                    if (_sidebarOver) {
                      _uncover();
                      afterBuild(_findPage.value);
                    } else {
                      _findPage.value();
                    }
                    return .handled;
                  },
                  autofocus: true,
                  skipTraversal: true,
                  child: _withSettings(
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
                                  crossAxisAlignment: .stretch,
                                  children: [
                                    FocusTraversalOrder(
                                      order: const NumericFocusOrder(2),
                                      child: FocusTraversalGroup(
                                        child: Rail(
                                          items: _railItems,
                                          selected: _section,
                                          onSelect: _pickSection,
                                          onSettings: _toggleSettings,
                                          trash: _trash(),
                                        ),
                                      ),
                                    ),
                                    if (!_narrow && _sidebarShown)
                                      _sidebarArea(),
                                    Expanded(
                                      child: FocusTraversalOrder(
                                        order: const NumericFocusOrder(4),
                                        child: FocusTraversalGroup(
                                          child: Covered(
                                            covered: _sidebarOver,
                                            child: _areas.around(
                                              .content,
                                              _content(),
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              if (_sidebarOver)
                                PositionedDirectional(
                                  key: const Key('sidebar over'),
                                  start: railWidth,
                                  end: 0,
                                  bottom: 0,
                                  top: WsMetrics.rowHeader,
                                  child: SidebarOver(
                                    onClose: _dismissSidebar,
                                    child: _sidebarArea(),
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
                                          child: TitleBar(),
                                        ),
                                        if (widget.workspace != null)
                                          PositionedDirectional(
                                            start: railWidth + WsMetrics.space1,
                                            top: WsMetrics.space3,
                                            width: entryWidth,
                                            child: CommandCenterEntry(
                                              compact: _narrow,
                                              onPressed: _showCommandCenter,
                                            ),
                                          ),
                                        PositionedDirectional(
                                          start: toggleStart,
                                          top: WsMetrics.space3,
                                          child: SidebarToggle(
                                            shown: _sidebarVisible,
                                            onToggle: _toggleSidebar,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                              PositionedDirectional(
                                start:
                                    (!_narrow && _sidebarShown
                                        ? railWidth + _width + WsMetrics.space3
                                        : toggleStart +
                                              WsMetrics.sizeButton +
                                              WsMetrics.space3) +
                                    WsMetrics.space3,
                                top: 0,
                                end: WsMetrics.space3,
                                height: WsMetrics.rowHeader,
                                child: FocusTraversalOrder(
                                  order: const NumericFocusOrder(3.5),
                                  child: _strip(),
                                ),
                              ),
                              if (_recent case final recent?)
                                Positioned.fill(
                                  child: RecentThreadList(threads: recent),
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
      ),
    );
  }

  Widget _strip() => Focus(
    focusNode: _stripFocus,
    child: TabStrip(
      tabs: _tabs,
      shown: !_overTabs,
      onSelect: _selectTab,
      onClose: _closeTab,
      onNew: () => _onTabs(_tabs.openNew),
      onGo: (by) => _onTabs(() => _tabs.go(by)),
    ),
  );

  Widget _sidebarArea() => FocusTraversalOrder(
    order: const NumericFocusOrder(3),
    child: FocusTraversalGroup(
      child: OpensAside(aside: _tabs.aside, child: _sidebar()),
    ),
  );

  Widget _sidebar() => SizedBox(
    width: _width,
    child: Stack(
      fit: StackFit.expand,
      children: [
        FocusTraversalGroup(child: _areas.around(.sidebar, _sidebarContent())),
        PositionedDirectional(
          top: WsMetrics.rowHeader,
          bottom: 0,
          end: 0,
          child: HeightHandle(
            label: 'Sidebar width',
            height: _width,
            min: 236,
            max: 400,
            focusable: true,
            horizontal: true,
            onDrag: (width) =>
                setState(() => _width = width ?? _layout.value.width),
            onResize: (width) {
              setState(() => _width = width);
              _saveLayout();
            },
          ),
        ),
      ],
    ),
  );

  Widget? _trash() {
    final state = widget.workspace;
    if (state == null && widget.workspaces == null) return null;
    final button = LiquidIconButton(
      icon: LucideIcons.trash,
      tooltip: 'Trash',
      onPressed: () => unawaited(
        showTrash(
          context,
          state,
          widget.workspaces,
          widget.state?.agents.list.value ?? const [],
        ),
      ),
    );
    return state == null ? button : TrashDrop(state: state, child: button);
  }

  Future<void> _moveWorkspace() async {
    final spaces = widget.workspaces!;
    final selected = spaces.selected!;
    final hosts = widget.agentHosts;
    final names = [
      if (hosts != null)
        for (final address in hosts.addresses)
          if (hosts.followsOf(address)?.workspace ==
              (hosts.value.areas[selected.dir] ?? selected.dir))
            '${_hostName(address)}${hosts.links.online(address) ? "" : " (last known)"}',
    ];
    if (names.isNotEmpty &&
        !await confirmAction(
          context,
          title:
              'Move the Workspace “${shownWorkspace(selected.name)}” to Trash?',
          action: 'Move to Trash',
          text:
              '${names.join(", ")} ${names.length == 1 ? "follows" : "follow"} this Workspace. They keep their current Capabilities.',
        )) {
      return;
    }
    if (!mounted || spaces.selected != selected) return;
    final session = widget.state;
    try {
      await spaces.moveToTrash(selected.dir);
      final gone = spaces.trashed
          .where((e) => e.original == selected.dir)
          .firstOrNull;
      if (gone == null) return;
      session?.notify(
        .info,
        'Moved the Workspace “${shownWorkspace(selected.name)}” to Trash',
        restoreWorkspace: true,
        undo: () => unawaited(
          spaces.restore(gone).onError((Object error, _) {
            session.notify(.error, 'Could not restore the Workspace: $error');
          }),
        ),
      );
    } on Object catch (error) {
      session?.notify(.error, 'Could not move the Workspace to Trash: $error');
    }
  }

  Widget _sidebarContent() => Sidebar(
    underTopRow: !_sidebarOver,
    section: _section,
    state: widget.state,
    workspace: widget.workspace,
    workspaceProblem: widget.workspaceProblem,
    workspaces: widget.workspaces,
    onUnopened: _unopened == null ? null : _showUnopened,
    onMoveWorkspace: widget.workspace != null && widget.workspaces != null
        ? () => unawaited(_moveWorkspace())
        : null,
    agentProblem: widget.agentProblem,
    capabilities: switch (widget.capabilities) {
      final caps? => CapabilitiesSidebar(
        proposals: widget.state != null,
        caps: caps,
        agents: widget.state?.agents.list.value ?? const [],
      ),
      null => null,
    },
    onPage: _showPage,
    onAutomations: _showAutomations,
    onNewSession: _newSession,
    onNewBuiltInThread: _newBuiltInThread,
    onShowSession: _showSession,
    onUpdates: ({required results}) => _showUpdates(results: results),
    onProjectSettings: _showProjectSettings,
    onMove: widget.state == null ? null : _continueElsewhere,
  );

  Widget _content() => Column(
    crossAxisAlignment: .stretch,
    children: [
      Expanded(
        child: _inCard(
          ListenableBuilder(
            listenable: .merge([
              _tabs,
              ?widget.workspace?.open,
              ?widget.state?.agents.list,
            ]),
            builder: (_, agent) => _surface(agent),
            child: _owned(_agentSurface),
          ),
          bottom: widget.state == null ? WsMetrics.space3 : 0,
        ),
      ),
      ?_owned(_statusBar),
    ],
  );

  Widget? _owned(Widget Function(SessionState state, ThreadSession thread) of) {
    final state = widget.state;
    if (state == null) return null;
    return OwnedSubtree(
      owner: state.current,
      builder: (thread) => of(state, thread),
    );
  }

  Widget _statusBar(SessionState state, ThreadSession _) => GitStatusBuilder(
    state: state,
    builder: (git) => ListenableBuilder(
      listenable: _panels!,
      builder: (context, _) => Semantics(
        container: true,
        child: StatusBar(
          conversations: _conversations?.status,
          state: state,
          keys: _panels.shows(.diff) ? diffKeys() : '',
          cells: widget.workspace?.selectedCells,
          working: widget.workspace?.working,
        ),
      ),
    ),
  );

  Widget _inCard(Widget child, {double bottom = WsMetrics.space3}) => Padding(
    padding: .fromLTRB(
      WsMetrics.space3,
      WsMetrics.rowHeader,
      WsMetrics.space3,
      bottom,
    ),
    child: Material(
      key: const Key('content card'),
      color: context.ws.card,
      clipBehavior: .antiAlias,
      borderRadius: .circular(WsMetrics.radius),
      child: child,
    ),
  );

  Widget _surface(Widget? agent) {
    final open = widget.workspace?.open.value;
    final caps = widget.capabilities;
    final unopened = _unopened;
    final entry = widget.workspaces?.selected;
    return IndexedStack(
      index: _overTabs && (unopened != null || caps != null)
          ? 3
          : open != null
          ? 1
          : _tabs.showsThread
          ? 0
          : 2,
      sizing: .expand,
      children: [
        KeyedSubtree(
          key: _threadSurface,
          child: agent ?? const SizedBox.shrink(),
        ),
        NotificationListener<ScrollEndNotification>(
          key: _pageSurface,
          onNotification: (event) {
            if (!_keptScroll.busy && identical(_tabs.selected, _shownTab)) {
              _leaveTab();
              _tabs.save();
            }
            return false;
          },
          child: PageStorage(
            bucket: _tabs.selected.storage,
            child: OpenItemPage(
              open: open,
              workspace: widget.workspace,
              sessions: widget.state,
              conversations: _conversations,
            ),
          ),
        ),
        open == null ? _withoutPlace() : const SizedBox.shrink(),
        if (unopened != null)
          UnopenedWorkspace(
            unopened: unopened,
            name: shownWorkspace(entry!.name),
            problem: widget.workspaces!.problem,
            onTryAgain: () => unawaited(widget.workspaces!.tryAgain()),
            onChoose: () => unawaited(widget.workspaces!.chooseMissingFile()),
            onStartNew: () => unawaited(widget.workspaces!.create()),
            onDelete: () =>
                unawaited(widget.workspaces!.deleteOlder(entry.dir)),
          )
        else if (caps != null)
          Column(
            children: [
              if (widget.state case final state?) LostToolsNotice(state),
              Expanded(
                child: CapabilitiesContent(
                  session: _overTabs ? widget.state : null,
                  caps: caps,
                  agents: widget.state?.agents.list.value ?? const [],
                ),
              ),
            ],
          ),
      ],
    );
  }

  Widget _withoutPlace() => switch (_tabs.selected) {
    OpenTab(place: NewPlace()) => NewTabPage(
      session: widget.state,
      workspace: widget.workspace,
      onNewPage: _newPage,
      onNewThread: _newSession,
      onSearch: _showCommandCenter,
      onThread: _openThread,
    ),
    OpenTab(place: ThreadPlace(:final address), :final label)
        when _tabs.waiting =>
      WaitingThread(
        title: label.title,
        text:
            widget.state?.hostProblems.value[address] ??
            'This thread opens once ${_hostName(address)} answers.',
        onHosts: () => _settings.value = .agentHosts,
      ),
    _ => const SizedBox.shrink(),
  };

  Widget? _pane<T extends Object>(T? owner, Widget Function(T owner) build) =>
      owner == null
      ? null
      : KeyedSubtree(key: ObjectKey(owner), child: build(owner));

  (SettingsSection?, String?, String, HostBackend)? _hosted;

  ProjectPlace? _settingsAt;
  String? _shownProvider;

  void _continueElsewhere(HostThread listed) =>
      unawaited(handoffSession(context, widget.state!, listed));

  void _showProjectSettings(ProjectPlace project) {
    _settingsAt = project;
    _settings.value = .projects;
  }

  void _showProviders(String? address, [String? instance]) {
    _shownProvider = instance;
    _settingsAt = (address: address, root: '');
    _settings.value = .providers;
  }

  void _showUpdates({UpdateScope? only, bool results = false}) {
    final state = widget.state;
    if (state == null) return;
    unawaited(
      showDialog<void>(
        context: context,
        builder: (_) => UpdateAllDialog(
          state: state,
          hosts: widget.agentHosts,
          nameOf: _hostName,
          only: only,
          results: results,
        ),
      ),
    );
  }

  String? get _settingsAddress => switch (_settingsAt) {
    final place? => place.address,
    null => widget.state?.viewAddress,
  };

  void _followHost() {
    final state = widget.state;
    final section = _settings.value;
    if (section == null) {
      _settingsAt = null;
      _shownProvider = null;
    }
    final address = _settingsAddress;
    final environment = state?.environmentOf(address);
    if (_hosted case (final shown?, final at, final known, _)
        when shown == section && at == address && known != environment) {
      return;
    }
    final host = state?.hostOf(address);
    _hosted = host == null ? null : (section, address, environment!, host);
  }

  Widget? _hostPane(Widget Function(HostBackend host) build) {
    final state = widget.state;
    if (_hosted case (_, final address, final environment, final host)
        when state != null) {
      return LiveHost(
        key: ValueKey((state, address, environment)),
        place: _hostName(address),
        report: widget._report,
        find: () => state.liveHost(address, environment),
        child: build(host),
      );
    }
    if (state == null) return null;
    return WaitingThread(
      title: _hostName(_settingsAddress),
      text: 'This agent host is not connected.',
      onHosts: () => _settings.value = .agentHosts,
    );
  }

  Widget _withSettings(Widget child) => ListenableBuilder(
    listenable: .merge([
      _settings,
      ?widget.state?.hostProblems,
      ?widget.workspace?.localModel,
    ]),
    builder: (context, _) {
      _followHost();
      return _Windows(
        children: [
          child,
          if (_settings.value case final section?)
            Positioned.fill(
              child: SettingsDialog(
                onClose: _toggleSettings,
                child: SettingsPage(
                  shortcuts: _shortcuts,
                  section: section,
                  finishing: widget.state?.finishing,
                  onAutomations: () {
                    _toggleSettings();
                    _showAutomations();
                  },
                  onSection: (next) => _settings.value = next,
                  appearance: widget.appearance,
                  cardSettings: _cardSettings,
                  onClose: _toggleSettings,
                  saveFailure: _saveFailure,
                  onDismissSaveFailure: () => _saveFailure.value = null,
                  chat: ChatPane(settings: _chatSettings, state: widget.state),
                  diffs: DiffsPane(settings: _diffSettings),
                  providers: _hostPane((host) {
                    final (_, address, environment, _) = _hosted!;
                    return ProvidersPane(
                      host: host,
                      notices: widget.state?.hostNotices,
                      address: address,
                      top: switch (widget.state?.hostNotices) {
                        final notices? => UpdatesLine(
                          notices: notices,
                          onUpdateAll: _showUpdates,
                        ),
                        null => null,
                      },
                      place: _hostName(address),
                      reveal: _shownProvider,
                      onChanged: widget.state?.providersChanged,
                      report: widget._report,
                      onAccess: (instance) => widget.state?.tellUsageAccess((
                        host: address,
                        environment: environment,
                        instance: instance,
                      )),
                    );
                  }),
                  threads: _hostPane(
                    (host) => ThreadsPane(
                      host: host,
                      onSaved: () =>
                          unawaited(widget.state?.readSnoozePresets()),
                    ),
                  ),
                  projects: _hostPane((host) => ProjectsPane(host: host)),
                  sourceControl: _hostPane(
                    (host) => SourceControlPane(
                      host: host,
                      onSaved: () => widget.state?.sourceControlSaved.value++,
                    ),
                  ),
                  worktrees: _hostPane((host) => WorktreesPane(host: host)),
                  labs: _hostPane((host) => LabsPane(host: host)),
                  general: switch ((
                    widget.workspace,
                    switch (widget.notifications) {
                      final settings? => NotificationsSection(
                        settings: settings,
                      ),
                      null => null,
                    },
                  )) {
                    (final workspace?, final notifications) =>
                      WorkspaceGeneralPane(
                        state: workspace,
                        notifications: notifications,
                        spelling: const SpellingSettings(),
                        licenses: const LicensesSection(),
                        dir: switch (widget.workspaces) {
                          final workspaces?
                              when workspaces.entries.isNotEmpty =>
                            workspaces.entries[workspaces.at].dir,
                          _ => 'Workspace',
                        },
                      ),
                    (null, final notifications?) => SettingsPane(
                      title: 'General',
                      children: [
                        notifications,
                        const SpellingSettings(),
                        const LicensesSection(),
                      ],
                    ),
                    _ => null,
                  },
                  localModel: switch (widget.workspace) {
                    final workspace? when workspace.localModel.model != null =>
                      LocalModelPane(
                        state: workspace,
                        onAutomation: (automation) {
                          _toggleSettings();
                          _showAutomations(automation);
                        },
                      ),
                    _ => null,
                  },
                  roles: _pane(
                    widget.workspace,
                    (workspace) => RolesPane(state: workspace),
                  ),
                  archive: _pane(
                    widget.state,
                    (state) => ArchivedThreadsPane(state: state),
                  ),
                  agentHosts: _pane(
                    widget.agentHosts,
                    (hosts) => AgentHostsPane(
                      hosts: hosts,
                      mayRemove: widget.state?.mayRemoveHost,
                      saveOutcome: (failure) => _saveOutcome(hosts, failure),
                      updateNews: widget.state?.hostNotices.updateNews,
                      updates: () => offeredCounts(
                        widget.state?.hostNotices.shownUpdates ?? const {},
                      ),
                      onUpdate: (only) => _showUpdates(only: only),
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    },
  );

  void _closeOverlay<T>(ValueNotifier<T> overlay, T closed) {
    overlay.value = closed;
    _focus.requestFocus();
  }

  Widget _withCommandCenter(Widget child) {
    final workspace = widget.workspace;
    if (workspace == null) {
      return ValueListenableBuilder(
        valueListenable: _automations,
        builder: (context, shown, _) =>
            _Windows(children: [child, if (shown) _automationList()]),
      );
    }
    return ListenableBuilder(
      listenable: .merge([
        _commandCenter,
        _automations,
        workspace.history,
        ?widget.state?.agents.list,
      ]),
      builder: (context, _) => _Windows(
        children: [
          child,
          if (workspace.history.value case final shown?)
            Positioned.fill(
              child: HistoryDialog(
                key: ValueKey(shown),
                state: workspace,
                agents: widget.state?.agents.list.value ?? const [],
                shown: shown,
                spaces: widget.workspaces,
                onClose: () => _closeOverlay(workspace.history, null),
                threads: widget.state?.recent.value ?? const [],
                onThread: (listed) {
                  _closeOverlay(workspace.history, null);
                  _openThread(listed);
                },
              ),
            ),
          if (_automations.value) _automationList(),
          if (_commandCenter.value)
            Positioned.fill(
              child: CommandCenter(
                state: workspace,
                sessions: widget.state,
                onClose: () => _closeOverlay(_commandCenter, false),
                onNewPage: _newPage,
                onSettings: _toggleSettings,
                onAutomations: _showAutomations,
                actions: () => [
                  ...threadActions(
                    this.context,
                    widget.state,
                    copies: _copies,
                    copyKeys: _shortcuts.value.label(.copyReference),
                    onPage: _showPage,
                    onPullRequest: _openPullRequest,
                    onSubagents: () => _panels!.show(.subagents),
                    onNewThread: (chosen) =>
                        _startThread(widget.state!, chosen),
                    onAddProject: () => _addProject(widget.state!),
                  ),
                  ...shellActions(
                    _shortcuts.value,
                    _actions,
                    onTheme: () => _settings.value = .appearance,
                  ),
                ],
                opens: () => capabilityOpens(
                  widget.capabilities,
                  onArea: () => _pickSection(.capabilities),
                  onEntry: _openCapability,
                ),
                finds: _skillFinds,
                threads: () => [
                  if (widget.state case final state?)
                    for (final listed in partitionThreads(
                      unscopedThreads(state),
                      state.clock(),
                    ).ordered)
                      (
                        listed: listed,
                        title: listed.thread.title,
                        project: projectName(listed.root),
                        open: () async => _openThread(listed),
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

  Widget _dropping(SessionState state, ThreadSession thread, Widget chat) =>
      ListenableBuilder(
        listenable: .merge([_settings, _page]),
        builder: (context, child) => ThreadDrop(
          state: state,
          thread: thread,
          enabled: _settings.value == null && _page.value == null,
          child: child!,
        ),
        child: chat,
      );

  Widget _agentSurface(SessionState state, ThreadSession thread) {
    final panels = _panels!;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        SessionHeader(
          state: state,
          card: _card,
          toggleFocus: _cardToggleFocus,
          onDetails: _toggleCard,
          panels: panels,
          onPanel: _togglePanel,
          onFind: _findInThread,
          onNewThread: _composerFocus.requestFocus,
          onMove: _continueElsewhere,
          onProjectSettings: _showProjectSettings,
        ),
        Expanded(
          child: Stack(
            children: [
              ListenableBuilder(
                listenable: .merge([_filePicker, _projectSearch, _page]),
                child: ListenableBuilder(
                  listenable: .merge([panels, thread.readingChat]),
                  builder: (context, _) {
                    panels.meetSession();
                    return SessionCardArea(
                      state: state,
                      workspace: widget.workspace,
                      sourceOpener: _sourceOpener,
                      settings: _cardSettings,
                      visibility: _card,
                      diffSettings: _diffSettings,
                      viewportWidth: MediaQuery.sizeOf(context).width,
                      panelOver: _panelOver,
                      onPanelDismiss: _hidePanel,
                      onChanges: _openDiff,
                      onRunScript: (script) =>
                          panels.runCommand(' ${script.command}'),
                      onPullRequest: _openPullRequest,
                      onDismiss: _closeCardPopover,
                      maximized: panels.tabs.maximized,
                      panel: !panels.tabs.shown
                          ? null
                          : ThreadRightPanel(
                              panels: panels,
                              diffSettings: _diffSettings,
                              cardSettings: _cardSettings,
                              onClose: _closePanelTabs,
                              onCloseTerminal: _closeTerminal,
                              onAddToChat: _addToChat,
                              onOpenDiff: (turn) => _openDiff(OneTurn(turn)),
                              onConnect: () => _settings.value = .agentHosts,
                              cards: _cards,
                              openCode: widget.capabilities == null
                                  ? null
                                  : _openCapability,
                            ),
                      child: _dropping(
                        state,
                        thread,
                        ListenableBuilder(
                          listenable: _diffSettings,
                          builder: (context, chat) => ChatCodeScope(
                            wrap: _diffSettings.value.wordWrap,
                            onRun: panels.runCommand,
                            onError: (text) => state.notify(.error, text),
                            child: chat!,
                          ),
                          child: ChatView(
                            state: state,
                            input: _areas.around(
                              .input,
                              ActionArea(
                                state: state,
                                composer: state.composerDrafts.composer,
                                composerFocus: _composerFocus,
                                chatSettings: _chatSettings,
                                shown: _threadShows,
                                openFile: _openFile,
                              ),
                            ),
                            cards: _cards,
                            finding: _finding,
                            onOpenDiff: (turn) => _openDiff(OneTurn(turn)),
                            onOpenTerminal: panels.openTerminal,
                            chatSettings: _chatSettings,
                            openCode: widget.capabilities == null
                                ? null
                                : _openCapability,
                          ),
                        ),
                      ),
                    );
                  },
                ),
                builder: (context, child) => Positioned.fill(
                  child: _Windows(
                    children: [
                      Positioned.fill(child: child!),
                      if (_page.value case final page?)
                        Positioned.fill(
                          child: SidePage(
                            key: _sidePage,
                            page: page,
                            state: state,
                            onClose: _closePage,
                            onSettings: (section) => _settings.value = section,
                            settings: _settings,
                            lists: _lists,
                            onAddProject: () => _addProject(state),
                            workspace: widget.workspace,
                            diffSettings: _diffSettings,
                          ),
                        ),
                      if (_filePicker.value)
                        Positioned.fill(
                          child: FilePicker(
                            git: thread.git.value.backend,
                            onOpen: _openFile,
                            onClose: () => _filePicker.value = false,
                          ),
                        ),
                      if (_projectSearch.value)
                        if (thread.session case final session?)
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
              FloatingServerBrowser(panels: panels),
            ],
          ),
        ),
      ],
    );
  }
}

class const _Windows({required final List<Widget> children})
    extends StatefulWidget {
  @override
  State<_Windows> createState() => _WindowsState();
}

class _WindowsState() extends State<_Windows> {
  final _left = <FocusNode?>[];

  @override
  void didUpdateWidget(_Windows old) {
    super.didUpdateWidget(old);
    final shown = widget.children.length - 1;
    while (_left.length < shown) {
      _left.add(primaryFocus);
    }
    if (_left.length == shown) return;
    final back = _left[shown];
    _left.length = shown;
    final held = primaryFocus;
    afterBuild(() {
      if (held?.parent == null && back?.parent != null) back!.requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      for (final (index, child) in widget.children.indexed)
        ExcludeFocus(
          excluding: index != widget.children.length - 1,
          child: child,
        ),
    ],
  );
}
