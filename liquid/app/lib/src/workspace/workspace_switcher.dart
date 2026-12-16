import 'dart:async';

import 'focus_gate.dart';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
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

class WorkspaceIcon extends StatelessWidget {
  const WorkspaceIcon({
    super.key,
    required this.dir,
    required this.name,
    required this.icon,
  });

  final String dir;
  final String name;
  final String icon;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (icon.isNotEmpty) {
      return SizedBox(
        width: 22,
        height: 22,
        child: Center(
          child: Text(
            icon,
            style: const TextStyle(fontSize: WsMetrics.fsUi, height: 1),
          ),
        ),
      );
    }
    final colors = [
      (ws.accent, ws.onAccent),
      (ws.data1, ws.onData),
      (ws.data2, ws.onData),
      (ws.data3, ws.onData),
    ];
    final (background, foreground) =
        colors[dir.codeUnits.fold(0, (sum, unit) => sum + unit) %
            colors.length];
    return Container(
      width: 22,
      height: 22,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: background,
        borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
      ),
      child: Text(
        _shown(name).characters.first.toUpperCase(),
        style: TextStyle(
          color: foreground,
          fontSize: WsMetrics.fsSmall,
          fontWeight: WsMetrics.fwSemibold,
        ),
      ),
    );
  }
}

class WorkspaceSwitcher extends StatelessWidget {
  const WorkspaceSwitcher({
    super.key,
    required this.state,
    required this.workspaces,
  });

  final WorkspaceState? state;
  final Workspaces? workspaces;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: Listenable.merge([state?.named, workspaces]),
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
                          alone: entries.length == 1,
                          workspaces: workspaces,
                        ),
                      )
                    else if (shown.any((item) => item.$1 == index))
                      Tooltip(
                        message: _shown(entry.name),
                        child: InkWell(
                          key: Key('workspace $index'),
                          borderRadius: BorderRadius.circular(
                            WsMetrics.radiusMd,
                          ),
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

class _Current extends StatefulWidget {
  const _Current({
    required this.state,
    required this.dir,
    required this.named,
    required this.alone,
    required this.workspaces,
  });

  final bool alone;
  final Workspaces? workspaces;

  final WorkspaceState? state;
  final String dir;
  final ({String name, String icon}) named;

  @override
  State<_Current> createState() => _CurrentState();
}

class _CurrentState extends State<_Current> {
  final _menu = OverlayPortalController();
  late final _name = StoredName(
    widget.named.name,
    rename: (name) => widget.state?.renameWorkspace(name) ?? Future.value(),
    restore: () async => mounted ? widget.state?.named.value.name : null,
    quitting: () => widget.state?.quitting ?? false,
    replaced: () {
      if (mounted) setState(() {});
    },
  );
  final _focus = FocusNode(debugLabel: 'Workspace name');
  Object? _request;

  @override
  void initState() {
    super.initState();
    widget.state?.finishing.add(_name.typed);
    _focus.addListener(_focused);
    if (widget.workspaces?.takeFresh() ?? false) {
      final request = widget.state?.beginNavigation();
      WidgetsBinding.instance.addPostFrameCallback((_) => _open(request));
    }
  }

  void _focused() {
    if (_focus.hasFocus) _request = widget.state?.beginNavigation();
  }

  @override
  void didUpdateWidget(_Current old) {
    super.didUpdateWidget(old);
    final unedited =
        !_focus.hasFocus || _name.controller.text == old.named.name;
    if (widget.named.name != old.named.name && unedited) {
      _name.show(widget.named.name);
      if (_focus.hasFocus) {
        focusAfterWait(
          _request,
          _focus,
          text: _name.controller,
          selection: TextSelection(
            baseOffset: 0,
            extentOffset: widget.named.name.length,
          ),
        );
      }
    }
  }

  @override
  void dispose() {
    widget.state?.finishing.remove(_name.typed);
    _name.write();
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _open(Object? request) {
    if (!mounted) return;
    setState(_menu.show);
    final text = _name.controller;
    focusAfterWait(
      request,
      _focus,
      text: text,
      selection: TextSelection(baseOffset: 0, extentOffset: text.text.length),
    );
  }

  void _close() {
    _name.write();
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  void _icon(String icon) =>
      unawaited(widget.state?.setWorkspaceIcon(icon).catchError((_) {}));

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final named = widget.named;
    return AnchoredMenu(
      controller: _menu,
      height: 220,
      onTapOutside: (_) => _close(),
      menu: (_) => FloatingPanel(
        key: const Key('workspace menu'),
        width: 216,
        padding: const EdgeInsets.all(WsMetrics.space3),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: WsMetrics.space2,
          children: [
            Container(
              height: 30,
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
              alignment: Alignment.centerLeft,
              decoration: BoxDecoration(
                color: ws.canvas,
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                border: Border.all(
                  color: ws.focus,
                  width: WsMetrics.focusWidth,
                ),
              ),
              child: TextField(
                key: const Key('workspace name'),
                controller: _name.controller,
                focusNode: _focus,
                onSubmitted: (_) => _close(),
                style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
                decoration: InputDecoration.collapsed(
                  hintText: unnamedWorkspace,
                  hintStyle: TextStyle(color: ws.textFaint),
                ),
              ),
            ),
            Text(
              'Icon',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textFaint,
              ),
            ),
            WorkspaceIconPicker(
              dir: widget.dir,
              name: named.name,
              icon: named.icon,
              onPick: _icon,
            ),
          ],
        ),
      ),
      child: InkWell(
        key: const Key('current workspace'),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        onTap: widget.state == null
            ? null
            : () => _menu.isShowing
                  ? _close()
                  : _open(widget.state?.beginNavigation()),
        child: Container(
          height: 28,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          decoration: BoxDecoration(
            color: widget.alone ? null : ws.selected,
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          ),
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              WorkspaceIcon(
                dir: widget.dir,
                name: named.name,
                icon: named.icon,
              ),
              Expanded(
                child: Text(
                  _shown(named.name),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: WsMetrics.fsSide,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _More extends StatefulWidget {
  const _More({required this.hidden, required this.workspaces});

  final List<(int, WorkspaceEntry)> hidden;
  final Workspaces workspaces;

  @override
  State<_More> createState() => _MoreState();
}

class _MoreState extends State<_More> {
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
      trigger: (open) => InkWell(
        key: const Key('more workspaces'),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        onTap: open,
        child: SizedBox(
          width: _cell,
          height: 28,
          child: Center(
            child: Text(
              '+${widget.hidden.length}',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
          ),
        ),
      ),
      entries: (_) => entries,
    );
  }
}

class WorkspaceIconPicker extends StatelessWidget {
  const WorkspaceIconPicker({
    super.key,
    required this.dir,
    required this.name,
    required this.icon,
    required this.onPick,
  });

  final String dir;
  final String name;
  final String icon;
  final ValueChanged<String> onPick;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        GridView.count(
          crossAxisCount: 8,
          shrinkWrap: true,
          physics: const NeverScrollableScrollPhysics(),
          children: [
            for (final choice in workspaceIcons)
              InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                onTap: () => onPick(choice),
                child: Container(
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: choice == icon ? ws.selected : null,
                    borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                  ),
                  child: Text(
                    choice,
                    style: const TextStyle(fontSize: WsMetrics.fsProse),
                  ),
                ),
              ),
          ],
        ),
        InkWell(
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          onTap: () => onPick(''),
          child: Container(
            height: 28,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                WorkspaceIcon(dir: dir, name: name, icon: ''),
                Flexible(
                  child: Text(
                    'Use the first letter',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      color: ws.textMuted,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
