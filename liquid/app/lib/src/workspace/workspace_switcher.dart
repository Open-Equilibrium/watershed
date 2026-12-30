import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../agent/side_row.dart';
import 'stored_name.dart';
import 'workspace_state.dart';
import 'workspaces.dart';

const workspaceIcons = [
  '🏡',
  '💼',
  '📚',
  '🧪',
  '🎨',
  '🧳',
  '💰',
  '⚽',
  '🎵',
  '🌱',
  '🚀',
  '🛠️',
  '📷',
  '🍳',
  '🐾',
  '❤️',
];

const _pill = 100.0;
const _cell = 30.0;

const unnamedWorkspace = 'Workspace';

String _shown(String name) => name.isEmpty ? unnamedWorkspace : name;

class const WorkspaceIcon({
  super.key,
  required final String dir,
  required final String name,
  required final String icon,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: sideIcon,
      height: sideIcon,
      alignment: .center,
      decoration: roundedBox(ws.raised, border: ws.border),
      child: Text(
        icon.isNotEmpty ? icon : _shown(name).characters.first.toUpperCase(),
        semanticsLabel: '',
        style: TextStyle(
          color: ws.text,
          fontSize: WsMetrics.fsSmall,
          height: 1,
          fontWeight: WsMetrics.fwSemibold,
        ),
      ),
    );
  }
}

class const WorkspaceSwitcher({
  super.key,
  required final WorkspaceState? state,
  required final Workspaces? workspaces,
  final VoidCallback? onUnopened,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: .merge([state?.named, workspaces]),
      builder: (context, _) {
        final workspaces = this.workspaces;
        final live = state?.named.value;
        final entries =
            workspaces?.entries ??
            [
              (
                dir: 'Workspace',
                name: live?.name ?? '',
                icon: live?.icon ?? '',
              ),
            ];
        final at = workspaces?.at ?? 0;
        final current = entries[at];
        final named = live ?? (name: current.name, icon: current.icon);
        return LayoutBuilder(
          builder: (context, constraints) {
            final others = [
              for (final (index, entry) in entries.indexed)
                if (index != at) (index, entry),
            ];
            final room = ((constraints.maxWidth - _pill - _cell) / _cell)
                .floor()
                .clamp(0, others.length);
            final shown = others.length <= room + 1
                ? others
                : others.take(room).toList();
            final hidden = others.skip(shown.length).toList();
            return SizedBox(
              height: WsMetrics.rowSide,
              child: Row(
                children: [
                  for (final (index, entry) in entries.indexed)
                    if (index == at)
                      Expanded(
                        child: _Current(
                          state: state,
                          dir: current.dir,
                          named: named,
                          workspaces: workspaces,
                          onUnopened: onUnopened,
                        ),
                      )
                    else if (shown.any((item) => item.$1 == index))
                      Tooltip(
                        message: _shown(entry.name),
                        child: InkButton(
                          key: Key('workspace $index'),
                          label: _shown(entry.name),
                          borderRadius: .circular(WsMetrics.radius),
                          onTap: () => unawaited(workspaces?.switchTo(index)),
                          child: SizedBox(
                            width: _cell,
                            height: 28,
                            child: Center(
                              child: WorkspaceIcon(
                                dir: entry.dir,
                                name: entry.name,
                                icon: entry.icon,
                              ),
                            ),
                          ),
                        ),
                      ),
                  if (hidden.isNotEmpty)
                    _More(hidden: hidden, workspaces: workspaces!)
                  else if (workspaces != null)
                    SizedBox(
                      width: _cell,
                      child: Center(
                        child: LiquidIconButton(
                          key: const Key('new workspace'),
                          icon: LucideIcons.plus,
                          tooltip: 'New Workspace',
                          onPressed: () => unawaited(workspaces.create()),
                        ),
                      ),
                    ),
                ],
              ),
            );
          },
        );
      },
    );
  }
}

class const _Current({
  required final WorkspaceState? state,
  required final String dir,
  required final ({String name, String icon}) named,
  required final Workspaces? workspaces,
  required final VoidCallback? onUnopened,
}) extends StatefulWidget {
  @override
  State<_Current> createState() => _CurrentState();
}

class _CurrentState() extends State<_Current> with NamedState<_Current> {
  final _menu = OverlayPortalController();

  @override
  WorkspaceState? get nameOwner => widget.state;

  @override
  String get nameLabel => 'Workspace name';

  @override
  String get storedName => (widget.state?.named.value ?? widget.named).name;

  @override
  Future<void> rename(String name) async => widget.state?.renameWorkspace(name);

  @override
  void initState() {
    super.initState();
    if (widget.workspaces?.takeFresh() ?? false) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _open());
    }
  }

  @override
  void didUpdateWidget(_Current old) {
    super.didUpdateWidget(old);
    final unedited =
        !nameFocus.hasFocus || name.controller.text == old.named.name;
    if (widget.named.name != old.named.name && unedited) {
      name.show(widget.named.name);
      if (nameFocus.hasFocus) _selectAll();
    }
  }

  void _open() {
    if (!mounted) return;
    setState(_menu.show);
    nameFocus.requestFocus();
    _selectAll();
  }

  void _selectAll() {
    final text = name.controller;
    text.selection = TextSelection(
      baseOffset: 0,
      extentOffset: text.text.length,
    );
  }

  void _close() {
    name.write();
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  void _icon(String icon) => widget.state?.setWorkspaceIcon(icon).ignore();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final named = widget.named;
    return AnchoredMenu(
      opener: true,
      controller: _menu,
      height: 220,
      onTapOutside: (_) => _close(),
      menu: (_) => FloatingPanel(
        key: const Key('workspace menu'),
        width: 216,
        padding: const .all(WsMetrics.space3),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space2,
          children: [
            Container(
              height: 30,
              padding: const .symmetric(horizontal: WsMetrics.space2),
              alignment: .centerLeft,
              decoration: roundedBox(
                ws.card,
                border: ws.focus,
                width: WsMetrics.focusWidth,
              ),
              child: TextField(
                key: const Key('workspace name'),
                controller: name.controller,
                focusNode: nameFocus,
                onSubmitted: (_) => _close(),
                style: uiStyle(ws.text),
                decoration: .collapsed(
                  hintText: unnamedWorkspace,
                  hintStyle: TextStyle(color: ws.textFaint),
                ),
              ),
            ),
            Text('Icon', style: smallStyle(ws.textFaint)),
            WorkspaceIconPicker(
              dir: widget.dir,
              name: named.name,
              icon: named.icon,
              onPick: _icon,
            ),
          ],
        ),
      ),
      child: InkButton(
        key: const Key('current workspace'),
        customBorder: sideRowShape,
        onTap: widget.state == null
            ? widget.onUnopened
            : () => _menu.isShowing ? _close() : _open(),
        child: Container(
          height: WsMetrics.rowSide,
          padding: const .fromSTEB(sideInset, 0, WsMetrics.space2, 0),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              WorkspaceIcon(
                dir: widget.dir,
                name: named.name,
                icon: named.icon,
              ),
              Flexible(
                child: OneLine(
                  _shown(named.name),
                  TextStyle(
                    fontSize: WsMetrics.fsSide,
                    fontWeight: WsMetrics.fwSemibold,
                    color: ws.text,
                  ),
                ),
              ),
              if (widget.onUnopened == null)
                SmallIcon(LucideIcons.chevronDown, ws.textMuted)
              else
                Icon(
                  LucideIcons.triangleAlert,
                  size: WsMetrics.iconSm,
                  color: ws.warning,
                  semanticLabel: 'did not open',
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class const _More({
  required final List<(int, WorkspaceEntry)> hidden,
  required final Workspaces workspaces,
}) extends StatefulWidget {
  @override
  State<_More> createState() => _MoreState();
}

class _MoreState() extends State<_More> {
  final _menu = OverlayPortalController();

  void _close() {
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    void run(VoidCallback action) {
      _close();
      action();
    }

    final entries = <MenuEntry>[
      for (final (index, entry) in widget.hidden)
        MenuRow(
          key: Key('workspace $index'),
          leading: WorkspaceIcon(
            dir: entry.dir,
            name: entry.name,
            icon: entry.icon,
          ),
          label: _shown(entry.name),
          onTap: () => run(() => unawaited(widget.workspaces.switchTo(index))),
        ),
      MenuRow(
        key: const Key('new workspace'),
        icon: LucideIcons.plus,
        label: 'New Workspace',
        onTap: () => run(() => unawaited(widget.workspaces.create())),
      ),
    ];
    return MenuButton<void>(
      controller: _menu,
      end: true,
      width: 200,
      trigger: (open) => InkButton(
        key: const Key('more workspaces'),
        label: 'More Workspaces',
        borderRadius: .circular(WsMetrics.radius),
        onTap: open,
        child: SizedBox(
          width: _cell,
          height: 28,
          child: Center(
            child: Text(
              '+${widget.hidden.length}',
              style: smallStyle(ws.textMuted),
            ),
          ),
        ),
      ),
      entries: (_) => entries,
    );
  }
}

class const WorkspaceIconPicker({
  super.key,
  required final String dir,
  required final String name,
  required final String icon,
  required final ValueChanged<String> onPick,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        GridView.count(
          crossAxisCount: 8,
          shrinkWrap: true,
          physics: const NeverScrollableScrollPhysics(),
          children: [
            for (final choice in workspaceIcons)
              InkButton(
                selected: choice == icon,
                borderRadius: .circular(WsMetrics.radius),
                onTap: () => onPick(choice),
                child: Container(
                  alignment: .center,
                  decoration: roundedBox(choice == icon ? ws.selected : null),
                  child: Text(
                    choice,
                    style: const TextStyle(fontSize: WsMetrics.fsProse),
                  ),
                ),
              ),
          ],
        ),
        MergeSemantics(
          child: InkButton(
            borderRadius: .circular(WsMetrics.radius),
            onTap: () => onPick(''),
            child: Container(
              height: 28,
              padding: const .symmetric(horizontal: WsMetrics.space1),
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  WorkspaceIcon(dir: dir, name: name, icon: ''),
                  Flexible(
                    child: OneLine(
                      'Use the first letter',
                      compactStyle(ws.textMuted),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}
