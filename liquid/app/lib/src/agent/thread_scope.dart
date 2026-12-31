import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../search_menu.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../session/sidebar_settings.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../while_shown.dart';
import 'project_picker.dart';
import '../owns.dart';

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

class const ThreadScopeButton({super.key, required final SessionState state})
    extends StatefulWidget {
  @override
  State<ThreadScopeButton> createState() => _ThreadScopeButtonState();
}

class _ThreadScopeButtonState() extends State<ThreadScopeButton> with Owns {
  late final _known = own(ValueNotifier<Set<ProjectPlace>>(const {}));

  SessionState get _state => widget.state;

  void _opened() {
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

  List<ProjectPlace> _projects(String typed) {
    final hidden = _state.sidebar.value.hiddenHosts;
    final words = searchWords(typed);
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
            holdsWords(projectName(place.root), words))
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
  Widget build(BuildContext context) => WhileShown(
    listenable: .merge([_state.sidebar, _state.recent]),
    builder: (context) {
      final ws = context.ws;
      final settings = _state.sidebar.value;
      final label = threadScopeLabel(_state);
      return MenuButton<void>(
        key: const Key('thread-scope'),
        width: WsMetrics.widthMenu + WsMetrics.space8,
        onOpen: _opened,
        trigger: (open) => Stack(
          alignment: .topEnd,
          children: [
            LiquidIconButton(
              icon: LucideIcons.listFilter,
              tooltip: label,
              on: settings.projects.isNotEmpty,
              onPressed: open,
            ),
            if (settings.hiddenHosts.isNotEmpty)
              IgnorePointer(child: ColourDot(ws.warning, size: 6)),
          ],
        ),
        panel: (
          height: 420,
          build: (hide) => ListenableBuilder(
            listenable: .merge([_known, _state.sidebar, _state.recent]),
            builder: (context, _) => SearchMenu(
              searchKey: const Key('thread-scope-search'),
              hint: 'Search projects...',
              empty: 'No projects yet',
              onClose: hide,
              find: (typed) => _find(typed, hide),
            ),
          ),
        ),
      );
    },
  );

  Found _find(String typed, VoidCallback hide) {
    final sidebar = _state.sidebar;
    final SidebarSettings(:projects, :hiddenHosts) = sidebar.value;
    final hosts = _state.hostAddresses;
    void only(List<ProjectPlace> places) {
      hide();
      unawaited(sidebar.showProjects(places));
    }

    return Found(
      [
        for (final place in _projects(typed))
          MenuRow(
            key: ValueKey(place),
            label: projectName(place.root),
            detail: hosts.length > 1 ? _state.hostNameOf(place.address) : null,
            checked: projects.contains(place),
            onTap: () => HardwareKeyboard.instance.isShiftPressed
                ? unawaited(sidebar.toggleProject(place))
                : only([place]),
          ),
      ],
      first: [
        if (typed.trim().isEmpty) ...[
          MenuRow(
            icon: LucideIcons.folderPlus,
            label: 'Add project',
            onTap: () {
              hide();
              unawaited(_add());
            },
          ),
          MenuRow(
            label: 'All projects',
            checked: projects.isEmpty,
            onTap: () => only(const []),
          ),
        ],
      ],
      last: [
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
      ],
    );
  }
}
