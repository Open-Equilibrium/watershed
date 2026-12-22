import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../session/sidebar_settings.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'project_picker.dart';

List<String> scopedNames(SessionState state) => [
  for (final project in state.sidebar.value.projects) projectName(project.root),
];

String threadScopeLabel(SessionState state) {
  final names = scopedNames(state);
  final hosts = state.hostAddresses;
  final hidden = state.sidebar.value.hiddenHosts;
  final shown = [
    for (final address in hosts)
      if (!hidden.contains(address)) address,
  ];
  return [
    names.isEmpty ? 'Projects' : 'Projects: ${names.join(', ')}',
    if (shown.length < hosts.length)
      switch (shown) {
        [] => 'No agent hosts',
        [final only] => state.hostNameOf(only),
        _ => '${shown.length} agent hosts',
      },
  ].join(' · ');
}

class ThreadScopeButton extends StatefulWidget {
  const ThreadScopeButton({super.key, required this.state});

  final SessionState state;

  @override
  State<ThreadScopeButton> createState() => _ThreadScopeButtonState();
}

class _ThreadScopeButtonState extends State<ThreadScopeButton> {
  final _query = TextEditingController();
  final _known = ValueNotifier<Set<ProjectPlace>>(const {});

  SessionState get _state => widget.state;

  @override
  void dispose() {
    _query.dispose();
    _known.dispose();
    super.dispose();
  }

  void _opened() {
    _query.clear();
    for (final address in _state.hostAddresses) {
      if (_state.answers(address)) unawaited(_read(address));
    }
  }

  Future<void> _read(String? address) async {
    try {
      final projects = await _state.hostProjectsOf(address);
      if (!mounted) return;
      _known.value = {
        ..._known.value,
        for (final project in projects) (address: address, root: project.root),
      };
    } on Object catch (_) {}
  }

  List<ProjectPlace> get _projects {
    final hidden = _state.sidebar.value.hiddenHosts;
    final typed = _query.text.trim().toLowerCase();
    final places = {
      ..._state.sidebar.value.projects,
      for (final listed in _state.recent.value)
        if (!listed.thread.archived)
          (address: listed.address, root: listed.root),
      for (final root in _state.projects.roots.value)
        (address: null, root: root),
      ..._known.value,
    };
    return [
      for (final place in places)
        if (!_state.isNoProjectRoot(place.root) &&
            !hidden.contains(place.address) &&
            projectName(place.root).toLowerCase().contains(typed))
          place,
    ]..sort(
      (a, b) =>
          projectName(a.root)
              .toLowerCase()
              .compareTo(projectName(b.root).toLowerCase()),
    );
  }

  Future<void> _add() async {
    final root = await pickProjectFolder(_state);
    if (root != null) {
      await _state.sidebar.showProjects([(address: null, root: root)]);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_state.sidebar, _state.recent]),
    builder: (context, _) {
      final ws = context.ws;
      final settings = _state.sidebar.value;
      final label = threadScopeLabel(_state);
      return MenuButton<VoidCallback>(
        key: const Key('thread-scope'),
        width: WsMetrics.widthMenu + WsMetrics.space8,
        onOpen: _opened,
        listenable: Listenable.merge([
          _query,
          _known,
          _state.sidebar,
          _state.recent,
        ]),
        trigger: (open) => Stack(
          alignment: AlignmentDirectional.topEnd,
          children: [
            LiquidIconButton(
              icon: LucideIcons.listFilter,
              tooltip: label,
              on: settings.projects.isNotEmpty,
              onPressed: open,
            ),
            if (settings.hiddenHosts.isNotEmpty)
              IgnorePointer(
                child: Container(
                  width: 6,
                  height: 6,
                  decoration: BoxDecoration(
                    color: ws.warning,
                    shape: BoxShape.circle,
                  ),
                ),
              ),
          ],
        ),
        entries: _entries,
        onSelected: (run) => run(),
      );
    },
  );

  List<MenuEntry> _entries(ValueChanged<VoidCallback> choose) {
    final sidebar = _state.sidebar;
    final SidebarSettings(:projects, :hiddenHosts) = sidebar.value;
    final hosts = _state.hostAddresses;
    final found = _projects;
    final typing = _query.text.trim().isNotEmpty;
    return [
      MenuWidget(_ScopeSearch(controller: _query)),
      if (!typing) ...[
        MenuRow(
          icon: LucideIcons.folderPlus,
          label: 'Add project',
          onTap: () => choose(() => unawaited(_add())),
        ),
        MenuRow(
          label: 'All projects',
          checked: projects.isEmpty,
          onTap: () => choose(() => unawaited(sidebar.showProjects(const []))),
        ),
      ],
      if (found.isEmpty && typing)
        const MenuRow(
          label: 'No matching projects.',
          disabledReason: 'Search for another name.',
        ),
      for (final place in found)
        MenuRow(
          key: ValueKey(place),
          label: projectName(place.root),
          detail: hosts.length > 1 ? _state.hostNameOf(place.address) : null,
          checked: projects.contains(place),
          onTap: () => HardwareKeyboard.instance.isShiftPressed
              ? unawaited(sidebar.toggleProject(place))
              : choose(() => unawaited(sidebar.showProjects([place]))),
        ),
      if (hosts.length > 1 || hiddenHosts.isNotEmpty) ...[
        const MenuDivider(),
        const MenuHeading('Agent hosts'),
        MenuRow(
          label: 'All agent hosts',
          checked: hiddenHosts.isEmpty,
          onTap: () => unawaited(
            sidebar.hideHosts(hiddenHosts.isEmpty ? hosts : const []),
          ),
        ),
        for (final address in hosts)
          MenuRow(
            key: ValueKey(('agent host', address)),
            label: _state.hostNameOf(address),
            checked: !hiddenHosts.contains(address),
            onTap: () => unawaited(sidebar.toggleHost(address)),
          ),
      ],
    ];
  }
}

class _ScopeSearch extends StatefulWidget {
  const _ScopeSearch({required this.controller});

  final TextEditingController controller;

  @override
  State<_ScopeSearch> createState() => _ScopeSearchState();
}

class _ScopeSearchState extends State<_ScopeSearch> {
  final _focus = FocusNode();

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: TextField(
      key: const Key('thread-scope-search'),
      controller: widget.controller,
      focusNode: _focus,
      style: const TextStyle(fontSize: WsMetrics.fsCompact),
      decoration: const InputDecoration.collapsed(
        hintText: 'Search projects...',
      ),
    ),
  );
}
