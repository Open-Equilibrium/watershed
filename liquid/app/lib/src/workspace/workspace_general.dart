import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
import 'focus_gate.dart';
import 'stored_name.dart';
import 'workspace_state.dart';
import 'workspace_switcher.dart';

String _count(int count, String one) =>
    '$count ${count == 1 ? one : '${one}s'}';

Future<void> renameArea(
  BuildContext context,
  WorkspaceState state,
  BridgeArea area,
) async {
  final name = await _askName(context, state, 'Rename area', area.name);
  if (name == null || name.trim().isEmpty || name == area.name) return;
  try {
    await state.renameArea(area.id, name.trim());
  } on Object catch (error) {
    state.report('Liquid did not rename this area: $error');
  }
}

Future<void> renamePage(
  BuildContext context,
  WorkspaceState state,
  BridgePage page,
) async {
  final title = await _askName(context, state, 'Rename page', page.title);
  if (title == null || title.trim().isEmpty || title == page.title) return;
  try {
    await state.rename(page.id, title.trim());
  } on Object catch (_) {
    if (state.areaOfPage(page.id) case final area?) {
      try {
        await state.readPages(area);
      } on Object catch (_) {}
    }
  }
}

Future<String?> _askName(
  BuildContext context,
  WorkspaceState state,
  String heading,
  String name,
) {
  final request = state.beginNavigation();
  return showDialog<String>(
    context: context,
    builder: (_) =>
        _RenameName(heading: heading, name: name, request: request),
  );
}

class _RenameName extends StatefulWidget {
  const _RenameName({
    required this.heading,
    required this.name,
    required this.request,
  });

  final String heading;
  final String name;
  final Object request;

  @override
  State<_RenameName> createState() => _RenameNameState();
}

class _RenameNameState extends State<_RenameName> {
  late final _name = TextEditingController(text: widget.name);
  final _focus = FocusNode(debugLabel: 'Name');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      focusAfterWait(
        widget.request,
        _focus,
        text: _name,
        selection: TextSelection(
          baseOffset: 0,
          extentOffset: widget.name.length,
        ),
      );
    });
  }

  @override
  void dispose() {
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _rename() => Navigator.of(context).pop(_name.text);

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.heading,
    actions: [
      PrimaryButton(label: 'Rename', shortcut: '⏎', onPressed: _rename),
    ],
    children: [
      TextField(
        key: const Key('rename name'),
        controller: _name,
        focusNode: _focus,
        onSubmitted: (_) => _rename(),
      ),
    ],
  );
}

class WorkspaceGeneralPane extends StatefulWidget {
  const WorkspaceGeneralPane({
    super.key,
    required this.state,
    this.dir = 'Workspace',
  });

  final WorkspaceState state;
  final String dir;

  @override
  State<WorkspaceGeneralPane> createState() => _WorkspaceGeneralPaneState();
}

class _WorkspaceGeneralPaneState extends State<WorkspaceGeneralPane> {
  WorkspaceState get _state => widget.state;

  late final _name = StoredName(
    _state.named.value.name,
    rename: _state.renameWorkspace,
    restore: () async => mounted ? _state.named.value.name : null,
    quitting: () => _state.quitting,
    replaced: () {
      if (mounted) setState(() {});
    },
  );
  final _focus = FocusNode(debugLabel: 'Workspace name');

  @override
  void initState() {
    super.initState();
    _state.finishing.add(_name.typed);
    _state.named.addListener(_named);
    _focus.addListener(() {
      if (!_focus.hasFocus) _name.write();
    });
  }

  void _named() {
    if (!_focus.hasFocus) _name.show(_state.named.value.name);
  }

  @override
  void dispose() {
    _state.finishing.remove(_name.typed);
    _state.named.removeListener(_named);
    _name.write();
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _newArea() async {
    try {
      final id = await _state.createArea('New area');
      if (!mounted) return;
      await renameArea(context, _state, BridgeArea(id: id, name: 'New area'));
    } on Object catch (error) {
      _state.report('Liquid did not add an area: $error');
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final label = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    return ListView(
      padding: const EdgeInsets.all(WsMetrics.space6),
      children: [
        Text(
          'General',
          style: Theme.of(context).textTheme.titleMedium
              ?.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        const SizedBox(height: WsMetrics.space4),
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(width: 160, child: Text('Workspace name', style: label)),
            SizedBox(
              width: 320,
              child: TextField(
                key: const Key('settings workspace name'),
                controller: _name.take(),
                focusNode: _focus,
                onSubmitted: (_) => _name.write(),
              ),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(width: 160, child: Text('Icon', style: label)),
            SizedBox(
              width: 320,
              child: ValueListenableBuilder(
                valueListenable: _state.named,
                builder: (context, named, _) => WorkspaceIconPicker(
                  dir: widget.dir,
                  name: named.name,
                  icon: named.icon,
                  onPick: (icon) => unawaited(
                    _state.setWorkspaceIcon(icon).catchError((_) {}),
                  ),
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space6),
        Row(
          children: [
            Expanded(
              child: Text(
                'Areas',
                style: Theme.of(context).textTheme.titleSmall
                    ?.copyWith(fontWeight: WsMetrics.fwSemibold),
              ),
            ),
            SecondaryButton(
              key: const Key('new area'),
              label: 'New area',
              onPressed: () => unawaited(_newArea()),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space2),
        ValueListenableBuilder(
          valueListenable: _state.areas,
          builder: (context, areas, _) => Column(
            children: [
              for (final area in areas) _AreaRow(state: _state, area: area),
            ],
          ),
        ),
        const SizedBox(height: WsMetrics.space3),
        Text(
          'An area groups Pages and Sources for Roles and encryption keys. '
          'Every authorized device still receives the whole Workspace; '
          'deciding per area which devices receive it follows later.',
          style: label,
        ),
      ],
    );
  }
}

class _AreaRow extends StatelessWidget {
  const _AreaRow({required this.state, required this.area});

  final WorkspaceState state;
  final BridgeArea area;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: Listenable.merge([
        state.pages(area.id),
        state.sources(area.id),
      ]),
      builder: (context, _) => Container(
        height: 40,
        decoration: BoxDecoration(
          border: Border(bottom: BorderSide(color: ws.border)),
        ),
        child: Row(
          children: [
            Expanded(child: Text(area.name)),
            Text(
              '${_count(state.pages(area.id).value.length, 'Page')}, '
              '${_count(state.sources(area.id).value.length, 'Source')}',
              style: TextStyle(
                color: ws.textMuted,
                fontSize: WsMetrics.fsCompact,
              ),
            ),
            MenuButton<VoidCallback>(
              key: Key('area menu ${area.id}'),
              tooltip: 'More actions',
              icon: LucideIcons.ellipsis,
              end: true,
              onSelected: (run) => run(),
              entries: (choose) => [
                MenuRow(
                  key: Key('rename ${area.id}'),
                  icon: LucideIcons.pencil,
                  label: 'Rename…',
                  onTap: () =>
                      choose(() => unawaited(renameArea(context, state, area))),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
