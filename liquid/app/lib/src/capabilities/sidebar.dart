import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/side_row.dart';
import '../menu.dart';
import '../rust/api/capabilities_area.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/explorer.dart' show SidebarHeading;
import 'area_state.dart';
import 'catalog_dialogs.dart';
import 'dialogs.dart';
import 'entry_menus.dart';
import 'sidebar_row.dart';
import 'sidebar_rows.dart';

const _blocked = 'Take over a host’s configuration first';

class CapabilitiesSidebar extends StatefulWidget {
  const CapabilitiesSidebar({
    super.key,
    required this.caps,
    this.agents = const [],
  });

  final CapabilitiesState caps;
  final List<HostAgent> agents;

  @override
  State<CapabilitiesSidebar> createState() => _CapabilitiesSidebarState();
}

class _CapabilitiesSidebarState extends State<CapabilitiesSidebar> {
  final _nodes = <String, FocusNode>{};
  final _scroll = ScrollController();
  var _under = false;

  CapabilitiesState get _caps => widget.caps;

  @override
  void dispose() {
    for (final node in _nodes.values) {
      node.dispose();
    }
    _scroll.dispose();
    super.dispose();
  }

  FocusNode _node(String id) =>
      _nodes.putIfAbsent(id, () => FocusNode(debugLabel: 'Capability $id'));

  void _open(CapabilityRow row) => row.folder ? _toggle(row) : _select(row.id);

  void _select(String id) => _caps.select(id);

  void _toggle(CapabilityRow row, {bool? open}) =>
      _caps.toggle(row.id, open: open, folder: row.folder);

  void _move(List<CapabilityRow> rows, CapabilityRow row, int by) {
    final at = rows.indexWhere((shown) => shown.id == row.id) + by;
    if (at >= 0 && at < rows.length) _node(rows[at].id).requestFocus();
  }

  KeyEventResult _key(
    List<CapabilityRow> rows,
    CapabilityRow row,
    KeyEvent event,
  ) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _move(rows, row, 1);
      case LogicalKeyboardKey.arrowUp:
        _move(rows, row, -1);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.space:
        _open(row);
      case LogicalKeyboardKey.arrowRight when row.unfolds:
        _toggle(row, open: true);
      case LogicalKeyboardKey.arrowLeft when row.unfolds && row.open:
        _toggle(row, open: false);
      case LogicalKeyboardKey.arrowLeft when row.parent != null:
        _node(row.parent!).requestFocus();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  EntryMenu? _menu(BridgeCapabilityTree tree, CapabilityRow row) {
    if (row.id.startsWith(liquidPrefix)) return null;
    if (tree.setOf(row.id) case final set?) {
      return setMenu(context, _caps, set, widget.agents);
    }
    if (tree.cliOf(row.id) case final cli?) {
      return cliMenu(context, _caps, cli);
    }
    for (final folder in tree.folders) {
      if (folder.id == row.id) return folderMenu(context, _caps, folder);
    }
    return switch (tree.find(row.id)) {
      final item? => itemMenu(context, _caps, item),
      null => null,
    };
  }

  Widget _heading(
    String text,
    String tooltip,
    VoidCallback? onNew, {
    List<MenuEntry> Function(Choose choose)? menu,
  }) {
    final blocked = _caps.seams.firstOpen() != null;
    Widget button(VoidCallback? press) => HeadingButton(
      tooltip: blocked ? _blocked : tooltip,
      onPressed: blocked ? null : press,
    );
    return SidebarHeading(
      text,
      trailing: Opacity(
        opacity: blocked ? 0.4 : 1,
        child: menu == null
            ? button(onNew)
            : MenuButton<VoidCallback>(
                trigger: button,
                end: true,
                entries: menu,
                onSelected: (run) => run(),
              ),
      ),
    );
  }

  Widget _faint(String text, {double size = WsMetrics.fsSide}) => Padding(
    padding: const EdgeInsetsDirectional.only(
      start: sideInset,
      bottom: WsMetrics.space1,
    ),
    child: Text(
      text,
      style: TextStyle(
        color: context.ws.textFaint,
        fontSize: size,
        height: WsMetrics.lhSmallDense / size,
      ),
    ),
  );

  Widget _row(
    BridgeCapabilityTree tree,
    List<CapabilityRow> rows,
    CapabilityRow row,
  ) {
    final selected = _caps.selected.value == row.id;
    return CapabilitySideRow(
      key: ValueKey(row.id),
      row: row,
      node: _node(row.id),
      selected: selected,
      mark: selected ? null : row.mark ?? _caps.seams.rowMark(row.id),
      menu: _menu(tree, row),
      onOpen: () => _open(row),
      onToggle: row.unfolds ? () => _toggle(row) : null,
      onKey: (event) => _key(rows, row, event),
    );
  }

  Widget _top() {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsetsDirectional.only(start: sideInset),
      child: SizedBox(
        height: WsMetrics.rowSide,
        child: Row(
          children: [
            Expanded(
              child: Text(
                'Capabilities',
                style: TextStyle(
                  color: ws.text,
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
            ),
            if (_caps.seams.firstOpen() == null)
              MenuButton<VoidCallback>(
                icon: LucideIcons.ellipsis,
                tooltip: 'Capabilities options',
                end: true,
                entries: (choose) => newEntryMenu(context, _caps, choose),
                onSelected: (run) => run(),
              ),
          ],
        ),
      ),
    );
  }

  bool _scrolled(ScrollMetricsNotification note) {
    final under = note.metrics.extentAfter > 0;
    if (under != _under) setState(() => _under = under);
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: Listenable.merge([
        _caps.tree,
        _caps.selected,
        _caps.notes,
        _caps.expanded,
        _caps.folded,
        _caps.seams.changes,
      ]),
      builder: (context, _) {
        final tree = _caps.tree.value;
        if (tree == null) return const SizedBox.shrink();
        final rows = CapabilityRows(_caps, tree);
        final all = rows.all;
        Iterable<Widget> shown(List<CapabilityRow> section) =>
            section.map((row) => _row(tree, all, row));
        final foot = _caps.seams.sidebarFoot();
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(
              child: NotificationListener<ScrollMetricsNotification>(
                onNotification: _scrolled,
                child: ClipRect(
                  clipper: const SideReach(),
                  child: Material(
                    type: MaterialType.transparency,
                    child: Semantics(
                      label: 'Capabilities',
                      container: true,
                      explicitChildNodes: true,
                      child: ListView(
                        controller: _scroll,
                        clipBehavior: Clip.none,
                        children: [
                          _top(),
                          _heading(
                            'Capability sets',
                            'New capability set…',
                            () => unawaited(newSetAsked(context, _caps)),
                          ),
                          if (rows.sets.isEmpty)
                            _faint('No capability sets yet'),
                          ...shown(rows.sets),
                          _heading(
                            'Instructions',
                            'New instruction',
                            () => unawaited(_caps.newInstruction()),
                          ),
                          _faint(
                            rows.instructions.isEmpty
                                ? 'No instructions yet'
                                : 'For every agent and project',
                            size: WsMetrics.fsSmall,
                          ),
                          ...shown(rows.instructions),
                          _heading(
                            'Skills',
                            'New skill or folder',
                            null,
                            menu: (choose) =>
                                newSkillMenu(context, _caps, choose),
                          ),
                          ...shown(rows.skills),
                          _heading(
                            'MCP servers',
                            'New MCP server…',
                            () => unawaited(newMcpServerAsked(context, _caps)),
                          ),
                          if (rows.servers.isEmpty)
                            _faint('No MCP servers yet'),
                          ...shown(rows.servers),
                          _heading(
                            'CLIs and scripts',
                            'Add CLI or script…',
                            () => unawaited(cliAsked(context, _caps)),
                          ),
                          ...shown(rows.clis),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
            if (foot != null)
              DecoratedBox(
                decoration: BoxDecoration(
                  border: Border(
                    top: BorderSide(
                      color: _under ? ws.border : Colors.transparent,
                    ),
                  ),
                ),
                child: foot,
              ),
          ],
        );
      },
    );
  }
}
