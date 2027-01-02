import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'import_files.dart';
import 'repository_add_dialog.dart';
import 'template_picker.dart';
import 'workspace_state.dart';

class const AreaAdditions(
  final WorkspaceState state, {
  required final String area,
  final String? parent,
  final SessionState? sessions,
  final String? page,
  final bool Function()? here,
}) {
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

  Future<void> import(BuildContext context) => pickImport(
    context,
    state,
    area: area,
    parent: parent,
    page: page,
    here: here,
  );

  List<MenuEntry> sources(
    BuildContext context,
    ValueChanged<Future<void> Function()> choose,
  ) => [
    MenuRow(
      key: const Key('add file source'),
      icon: LucideIcons.folder,
      label: SourcePlatform.separateFolders ? 'File…' : 'File or folder…',
      onTap: () => choose(file),
    ),
    if (SourcePlatform.separateFolders)
      MenuRow(
        key: const Key('add folder source'),
        icon: LucideIcons.folderOpen,
        label: 'Folder…',
        onTap: () => choose(
          () =>
              state.pickSource(area, parent: parent, here: here, folder: true),
        ),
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

class const StartChoices({
  super.key,
  required final WorkspaceState state,
  required final String area,
  final String? parent,
  final String? page,
  final SessionState? sessions,
  final VoidCallback? onLeave,
}) extends StatefulWidget {
  @override
  State<StartChoices> createState() => StartChoicesState();
}

class StartChoicesState() extends State<StartChoices> {
  final _nodes = [
    for (final name in ['template', 'table', 'source', 'import'])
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
    if (event is KeyUpEvent) return .ignored;
    final keys = Keymap.of(context);
    if (keys.pressed(event, .goBack) || keys.pressed(event, .goForward)) {
      return .ignored;
    }
    final forward = Directionality.of(context) == .ltr;
    final by = switch (event.logicalKey) {
      .arrowRight => forward ? 1 : -1,
      .arrowLeft => forward ? -1 : 1,
      _ => 0,
    };
    if (by != 0) {
      _nodes[(_at + by) % _nodes.length].requestFocus();
      return .handled;
    }
    final leave = widget.onLeave;
    final back =
        event.logicalKey == .escape ||
        event.logicalKey == .tab && HardwareKeyboard.instance.isShiftPressed;
    if (leave == null || !back) return .ignored;
    leave();
    return .handled;
  }

  AreaAdditions get _add => AreaAdditions(
    widget.state,
    area: widget.area,
    parent: widget.parent,
    sessions: widget.sessions,
    page: switch (widget.page) {
      final page? when !widget.state.unsaved.holds(page) => page,
      _ => null,
    },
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
          Directionality.of(context) == .ltr ? -_Choice.inset : _Choice.inset,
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
              LucideIcons.upload,
              'Import…',
              () => unawaited(_run(() => _add.import(context))),
            ),
          ],
        ),
      ),
    ),
  );
}

class const _Choice({
  required final FocusNode focusNode,
  required final IconData icon,
  required final String label,
  required final bool opens,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  static const inset = WsMetrics.space3;

  static const _shape = RoundedRectangleBorder(
    borderRadius: .all(.circular(WsMetrics.radius)),
  );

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
            padding: const .symmetric(horizontal: inset),
            decoration: ShapeDecoration(
              shape: _shape,
              color: hovered ? ws.hover : null,
            ),
            child: Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space2,
              children: [
                SmallIcon(icon, color),
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: compactStyle(color),
                  ),
                ),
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
