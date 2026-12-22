import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_add_dialog.dart';
import 'template_picker.dart';
import 'workspace_state.dart';

class AreaAdditions {
  const AreaAdditions(
    this.state, {
    required this.area,
    this.parent,
    this.sessions,
    this.here,
  });

  final WorkspaceState state;
  final String area;
  final String? parent;
  final SessionState? sessions;
  final bool Function()? here;

  Future<void> template(BuildContext context) =>
      showTemplatePicker(context, state, area: area, parent: parent);

  Future<void> file() => state.pickSource(area, parent: parent, here: here);

  Future<void> repository(BuildContext context, SessionState sessions) =>
      showRepositoryAddDialog(
        context,
        sessions: sessions,
        workspace: state,
        area: area,
        parent: parent,
        here: here,
      );

  Future<void> markdown() =>
      state.pickMarkdown(area, parent: parent, here: here);

  List<MenuEntry> sources(
    BuildContext context,
    ValueChanged<Future<void> Function()> choose,
  ) => [
    MenuRow(
      key: const Key('add file source'),
      icon: LucideIcons.folder,
      label: 'File or folder…',
      onTap: () => choose(file),
    ),
    if (sessions case final sessions?)
      MenuRow(
        key: const Key('add repository'),
        icon: LucideIcons.folderGit,
        label: 'GitHub repository…',
        onTap: () => choose(() => repository(context, sessions)),
      ),
  ];
}

class StartChoices extends StatefulWidget {
  const StartChoices({
    super.key,
    required this.state,
    required this.area,
    this.parent,
    this.page,
    this.sessions,
    this.onLeave,
  });

  final WorkspaceState state;
  final String area;
  final String? parent;
  final String? page;
  final SessionState? sessions;
  final VoidCallback? onLeave;

  @override
  State<StartChoices> createState() => StartChoicesState();
}

class StartChoicesState extends State<StartChoices> {
  final _nodes = [
    for (final name in ['template', 'table', 'source', 'markdown'])
      FocusNode(debugLabel: 'Start with $name'),
  ];
  var _at = 0;

  @override
  void initState() {
    super.initState();
    _reach(0);
    for (final (index, node) in _nodes.indexed) {
      node.addListener(() {
        if (node.hasFocus) _reach(index);
      });
    }
  }

  @override
  void dispose() {
    for (final node in _nodes) {
      node.dispose();
    }
    super.dispose();
  }

  void enter() => _nodes[_at].requestFocus();

  void _reach(int index) {
    _at = index;
    for (final (other, node) in _nodes.indexed) {
      node.skipTraversal = other != index;
    }
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final forward = Directionality.of(context) == TextDirection.ltr;
    final by = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowRight => forward ? 1 : -1,
      LogicalKeyboardKey.arrowLeft => forward ? -1 : 1,
      _ => 0,
    };
    if (by != 0) {
      _nodes[(_at + by) % _nodes.length].requestFocus();
      return KeyEventResult.handled;
    }
    final leave = widget.onLeave;
    final back =
        event.logicalKey == LogicalKeyboardKey.escape ||
        event.logicalKey == LogicalKeyboardKey.tab &&
            HardwareKeyboard.instance.isShiftPressed;
    if (leave == null || !back) return KeyEventResult.ignored;
    leave();
    return KeyEventResult.handled;
  }

  AreaAdditions get _add => AreaAdditions(
    widget.state,
    area: widget.area,
    parent: widget.parent,
    sessions: widget.sessions,
    here: () => mounted,
  );

  Future<void> _run(Future<void> Function() add) async {
    await add();
    if (mounted) widget.onLeave?.call();
  }

  void _table() {
    final state = widget.state;
    if (widget.page == null) state.newPage(widget.area, parent: widget.parent);
    widget.onLeave?.call();
    unawaited(
      state
          .addTable(widget.page ?? state.open.value!.page)
          .catchError((Object _) {}),
    );
  }

  Widget _choice(
    int index,
    IconData icon,
    String label,
    VoidCallback? onPressed, {
    bool opens = false,
  }) => _Choice(
    focusNode: _nodes[index],
    icon: icon,
    label: label,
    opens: opens,
    onPressed: onPressed ?? () {},
  );

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: 'Start with',
    child: Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) => _key(event),
      child: Transform.translate(
        offset: Offset(
          Directionality.of(context) == TextDirection.ltr
              ? -_Choice.inset
              : _Choice.inset,
          0,
        ),
        child: Wrap(
          spacing: WsMetrics.space1,
          children: [
            _choice(
              0,
              LucideIcons.layoutGrid,
              'From template…',
              () => unawaited(_run(() => _add.template(context))),
            ),
            _choice(1, LucideIcons.table, 'Table', _table),
            MenuButton<Future<void> Function()>(
              trigger: (open) => _choice(
                2,
                LucideIcons.folder,
                'Add Source',
                open,
                opens: true,
              ),
              onSelected: (add) => unawaited(_run(add)),
              entries: (choose) => _add.sources(context, choose),
            ),
            _choice(
              3,
              LucideIcons.fileText,
              'Import Markdown…',
              () => unawaited(_run(_add.markdown)),
            ),
          ],
        ),
      ),
    ),
  );
}

class _Choice extends StatelessWidget {
  const _Choice({
    required this.focusNode,
    required this.icon,
    required this.label,
    required this.opens,
    required this.onPressed,
  });

  static const inset = WsMetrics.space3;

  static const _shape = RoundedRectangleBorder(
    borderRadius: BorderRadius.all(Radius.circular(WsMetrics.radius)),
  );

  final FocusNode focusNode;
  final IconData icon;
  final String label;
  final bool opens;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ChromeButton(
      label: label,
      focusNode: focusNode,
      onPressed: onPressed,
      builder: (context, hovered, focused) {
        final color = hovered || focused ? ws.text : ws.textMuted;
        return FocusRing(
          shown: focused,
          shape: _shape,
          child: Container(
            height: WsMetrics.rowSide,
            padding: const EdgeInsets.symmetric(horizontal: inset),
            decoration: ShapeDecoration(
              shape: _shape,
              color: hovered ? ws.hover : null,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: WsMetrics.space2,
              children: [
                Icon(icon, size: WsMetrics.iconSm, color: color),
                Text(label, style: compactStyle(color)),
                if (opens)
                  Icon(LucideIcons.chevronDown, size: 12, color: color),
              ],
            ),
          ),
        );
      },
    );
  }
}
