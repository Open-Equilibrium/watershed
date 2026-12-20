import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/session_menus.dart';
import '../agent/side_row.dart';
import '../controls.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/handoff.dart' show BridgeConfigKind;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/explorer.dart' show SidebarHeading;
import 'area_header.dart';
import 'area_state.dart';
import 'dialogs.dart';

const _blocked = 'Take over a host’s configuration first';

class _Row {
  const _Row({
    required this.id,
    required this.name,
    required this.label,
    this.depth = 0,
    this.icon,
    this.folder,
    this.open = false,
    this.parent,
    this.liquid = false,
    this.pale = false,
    this.skill,
  });

  final String id;
  final String name;
  final String label;
  final int depth;
  final IconData? icon;
  final String? folder;
  final bool open;
  final String? parent;
  final bool liquid;
  final bool pale;
  final BridgeSkillEntry? skill;
}

class CapabilitiesSidebar extends StatefulWidget {
  const CapabilitiesSidebar({super.key, required this.caps});

  final CapabilitiesState caps;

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

  String _marked(String id, String label) => switch (_caps.seams.rowMark(id)) {
    final mark? => '$label, ${mark.toLowerCase()}',
    null => label,
  };

  List<_Row> _files(BridgeSkillEntry skill) => [
    for (final file in skill.files)
      _Row(
        id: file.id,
        name: file.name.split('/').last,
        label: _marked(file.id, '${file.name} in ${skill.name}'),
        depth: 1,
        parent: skill.id,
        icon: file.kind == BridgeCapabilityKind.skillPage
            ? LucideIcons.fileText
            : null,
      ),
  ];

  List<_Row> _skills(BridgeCapabilityTree tree) {
    final open = _caps.expanded.value;
    return [
      for (final skill in tree.skills) ...[
        _Row(
          id: skill.id,
          name: skill.name,
          label: _marked(
            skill.id,
            '${skill.name}, skill, ${open.contains(skill.id) ? 'expanded' : 'collapsed'}',
          ),
          folder: skill.id,
          open: open.contains(skill.id),
          skill: skill,
        ),
        if (open.contains(skill.id)) ..._files(skill),
      ],
      for (final skill in tree.liquidSkills) ...[
        _Row(
          id: liquidId(skill.name),
          name: skill.name,
          label: '${skill.name}, Liquid’s skill, read-only',
          folder: liquidId(skill.name),
          open: open.contains(liquidId(skill.name)),
          liquid: true,
        ),
        if (open.contains(liquidId(skill.name)))
          for (final file in skill.files)
            if (file.name != 'SKILL.md')
              _Row(
                id: liquidId(skill.name, file.name),
                name: file.name.split('/').last,
                label: '${file.name} in ${skill.name}, read-only',
                depth: 1,
                parent: liquidId(skill.name),
                liquid: true,
              ),
      ],
    ];
  }

  List<_Row> _plain(List<BridgeCapabilityEntry> entries, IconData icon) => [
    for (final entry in entries)
      _Row(
        id: entry.id,
        name: entry.name,
        label: _marked(entry.id, entry.name),
        icon: icon,
      ),
  ];

  List<_Row> _hostOnly(BridgeConfigKind kind, IconData? icon) => [
    for (final item in _caps.seams.hostOnly())
      if (item.block.kind == kind)
        _Row(
          id: item.id,
          name: item.name,
          label: '${_marked(item.id, item.name)}, only on an agent host',
          icon: icon,
          pale: true,
        ),
  ];

  void _move(List<_Row> rows, _Row row, int by) {
    final at = rows.indexWhere((shown) => shown.id == row.id) + by;
    if (at >= 0 && at < rows.length) _node(rows[at].id).requestFocus();
  }

  KeyEventResult _key(List<_Row> rows, _Row row, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _move(rows, row, 1);
      case LogicalKeyboardKey.arrowUp:
        _move(rows, row, -1);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.space:
        _caps.select(row.id);
      case LogicalKeyboardKey.arrowRight when row.folder != null:
        _caps.toggle(row.folder!, open: true);
      case LogicalKeyboardKey.arrowLeft when row.folder != null && row.open:
        _caps.toggle(row.folder!, open: false);
      case LogicalKeyboardKey.arrowLeft when row.parent != null:
        _node(row.parent!).requestFocus();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Widget _heading(String text, String tooltip, VoidCallback onNew) {
    final blocked = _caps.seams.firstOpen() != null;
    return SidebarHeading(
      text,
      trailing: Opacity(
        opacity: blocked ? 0.4 : 1,
        child: HeadingButton(
          tooltip: blocked ? _blocked : tooltip,
          onPressed: blocked ? null : onNew,
        ),
      ),
    );
  }

  Widget _none(String text) => Padding(
    padding: const EdgeInsetsDirectional.only(
      start: sideInset,
      top: WsMetrics.space1,
      bottom: WsMetrics.space1,
    ),
    child: Text(
      text,
      style: TextStyle(
        color: context.ws.textFaint,
        fontSize: WsMetrics.fsSide,
        height: WsMetrics.lhSide / WsMetrics.fsSide,
      ),
    ),
  );

  Widget _row(List<_Row> rows, _Row row) {
    final selected = _caps.selected.value == row.id;
    final shown = _CapRow(
      key: ValueKey(row.id),
      row: row,
      node: _node(row.id),
      selected: selected,
      mark: selected ? null : _caps.seams.rowMark(row.id),
      onOpen: () => _caps.select(row.id),
      onToggle: row.folder == null ? null : () => _caps.toggle(row.folder!),
      onKey: (event) => _key(rows, row, event),
    );
    final skill = row.skill;
    if (skill == null) return shown;
    final item = _caps.find(skill.id);
    if (item == null) return shown;
    return RowMenu(
      key: ValueKey('menu ${row.id}'),
      actions: [
        for (final action in itemActions(context, _caps, item))
          action == null
              ? null
              : RowAction(action.label, action.run, danger: action.danger),
      ],
      builder: (context, menu, _) => _CapRow(
        row: row,
        node: _node(row.id),
        selected: selected,
        mark: selected ? null : _caps.seams.rowMark(row.id),
        menu: menu,
        onOpen: () => _caps.select(row.id),
        onToggle: () => _caps.toggle(row.folder!),
        onKey: (event) => _key(rows, row, event),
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
        _caps.expanded,
        _caps.seams.changes,
      ]),
      builder: (context, _) {
        final tree = _caps.tree.value;
        if (tree == null) return const SizedBox.shrink();
        final instructions = [
          ..._plain(tree.instructions, LucideIcons.fileText),
          ..._hostOnly(BridgeConfigKind.instruction, LucideIcons.fileText),
        ];
        final skills = [
          ..._skills(tree),
          ..._hostOnly(BridgeConfigKind.skill, null),
        ];
        final servers = [
          ..._plain(tree.mcpServers, LucideIcons.code),
          ..._hostOnly(BridgeConfigKind.mcpServer, LucideIcons.code),
        ];
        final rows = [...instructions, ...skills, ...servers];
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
                          _heading(
                            'Instructions',
                            'New instruction',
                            () => unawaited(_caps.newInstruction()),
                          ),
                          if (instructions.isEmpty)
                            _none('No instructions yet'),
                          for (final row in instructions) _row(rows, row),
                          _heading(
                            'Skills',
                            'New skill…',
                            () => unawaited(newSkillAsked(context, _caps)),
                          ),
                          for (final row in skills) _row(rows, row),
                          _heading(
                            'MCP servers',
                            'New MCP server…',
                            () => unawaited(newMcpServerAsked(context, _caps)),
                          ),
                          if (servers.isEmpty) _none('No MCP servers yet'),
                          for (final row in servers) _row(rows, row),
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

class _CapRow extends StatelessWidget {
  const _CapRow({
    super.key,
    required this.row,
    required this.node,
    required this.selected,
    required this.onOpen,
    required this.onKey,
    this.onToggle,
    this.mark,
    this.menu,
  });

  final _Row row;
  final FocusNode node;
  final bool selected;
  final VoidCallback onOpen;
  final VoidCallback? onToggle;
  final KeyEventResult Function(KeyEvent event) onKey;
  final String? mark;
  final Widget? menu;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final controls = menu == null ? 0.0 : WsMetrics.rowMenu;
    final text = TextStyle(
      color: row.pale
          ? ws.textFaint
          : selected
          ? ws.text
          : ws.textMuted,
      fontSize: WsMetrics.fsSide,
      height: WsMetrics.lhSide / WsMetrics.fsSide,
      fontWeight: selected ? WsMetrics.fwSemibold : null,
    );
    final toggle = onToggle;
    final content = Container(
      height: WsMetrics.rowSide,
      padding: EdgeInsetsDirectional.only(
        start: sideInset + row.depth * 18,
        end: selected
            ? math.max(sideInset, SoftStart.endPadding - controls)
            : sideInset,
      ),
      child: Row(
        children: [
          SizedBox(
            width: 18,
            child: Center(
              child: toggle != null
                  ? Tooltip(
                      message:
                          '${row.open ? 'Hide' : 'Show'} ${row.name} files',
                      child: Semantics(
                        button: true,
                        expanded: row.open,
                        label: '${row.name} files',
                        onTap: toggle,
                        child: GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: toggle,
                          child: Icon(
                            row.open
                                ? LucideIcons.chevronDown
                                : LucideIcons.chevronRight,
                            size: WsMetrics.iconSm,
                            color: ws.textMuted,
                          ),
                        ),
                      ),
                    )
                  : row.icon == null
                  ? null
                  : Icon(row.icon, size: WsMetrics.iconSm, color: ws.textFaint),
            ),
          ),
          const SizedBox(width: WsMetrics.space2),
          Expanded(
            child: ExcludeSemantics(
              child: Text(
                row.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: text,
              ),
            ),
          ),
          if (row.liquid && row.depth == 0)
            ExcludeSemantics(child: _LiquidChip()),
          if (mark case final mark?)
            ExcludeSemantics(
              child: Text(
                mark,
                style: TextStyle(
                  color: ws.warning,
                  fontSize: WsMetrics.fsSmall,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
            ),
          ?menu,
        ],
      ),
    );
    return Semantics(
      label: row.label,
      selected: selected,
      child: Focus(
        focusNode: node,
        onKeyEvent: (_, event) => onKey(event),
        child: InkWell(
          onTap: () {
            node.requestFocus();
            onOpen();
          },
          canRequestFocus: false,
          customBorder: sideRowShape,
          child: ListenableBuilder(
            listenable: node,
            builder: (context, child) => FocusRing(
              shown: node.hasFocus,
              shape: sideRowShape,
              child: child!,
            ),
            child: selected ? SoftStart(child: content) : content,
          ),
        ),
      ),
    );
  }
}

class _LiquidChip extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Text(
        'Liquid',
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
      ),
    );
  }
}
