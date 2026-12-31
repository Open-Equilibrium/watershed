import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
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
  final name = await askName(context, 'Rename area', area.name);
  if (name == null || name.trim().isEmpty || name == area.name) return;
  await storeAreaName(state, area.id, name.trim());
}

Future<bool> storeAreaName(
  WorkspaceState state,
  String area,
  String name,
) async {
  try {
    await state.renameArea(area, name);
    return true;
  } on Object catch (error) {
    state.report('Liquid did not rename this area: $error');
    return false;
  }
}

Future<void> renameTable(
  BuildContext context,
  WorkspaceState state,
  BridgeTable table,
) async {
  final name = (await askName(context, 'Rename Table', table.name))?.trim();
  if (name != null && name.isNotEmpty && name != table.name) {
    state
        .apply(mutation(.renameDatabase, block: table.id, text: name))
        .ignore();
  }
}

Future<void> renamePage(
  BuildContext context,
  WorkspaceState state,
  BridgePage page,
) async {
  final title = await askName(context, 'Rename page', page.title);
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

Future<String?> askName(
  BuildContext context,
  String heading,
  String name, {
  String action = 'Rename',
}) {
  return showDialog<String>(
    context: context,
    builder: (_) => _RenameName(heading: heading, name: name, action: action),
  );
}

class const _RenameName({
  required final String heading,
  required final String action,
  required final String name,
}) extends StatefulWidget {
  @override
  State<_RenameName> createState() => _RenameNameState();
}

class _RenameNameState() extends State<_RenameName> {
  late final _name = TextEditingController(text: widget.name);
  final _focus = FocusNode(debugLabel: 'Name');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _focus.requestFocus();
      _name.selection = TextSelection(
        baseOffset: 0,
        extentOffset: widget.name.length,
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
      PrimaryButton(label: widget.action, shortcut: '⏎', onPressed: _rename),
    ],
    children: [
      Semantics(
        label: 'Name',
        child: TextField(
          key: const Key('rename name'),
          controller: _name,
          focusNode: _focus,
          onSubmitted: (_) => _rename(),
        ),
      ),
    ],
  );
}

class const WorkspaceGeneralPane({
  super.key,
  required final WorkspaceState state,
  final String dir = 'Workspace',
  final Widget? notifications,
  final Widget? spelling,
  final Widget? licenses,
}) extends StatefulWidget {
  @override
  State<WorkspaceGeneralPane> createState() => _WorkspaceGeneralPaneState();
}

class _WorkspaceGeneralPaneState()
    extends State<WorkspaceGeneralPane>
    with NamedState<WorkspaceGeneralPane> {
  WorkspaceState get _state => widget.state;

  @override
  WorkspaceState get nameOwner => _state;

  @override
  String get nameLabel => 'Workspace name';

  @override
  String get storedName => _state.named.value.name;

  @override
  Future<void> rename(String name) => _state.renameWorkspace(name);

  @override
  void initState() {
    super.initState();
    _state.named.addListener(showName);
  }

  @override
  void dispose() {
    _state.named.removeListener(showName);
    super.dispose();
  }

  void _newArea() {
    final id = newId();
    unawaited(
      _state
          .createArea('New area', id: id)
          .then<void>(
            (_) {},
            onError: (Object error) =>
                _state.report('Liquid did not add an area: $error'),
          ),
    );
    if (!mounted) return;
    unawaited(
      renameArea(context, _state, BridgeArea(id: id, name: 'New area')),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final label = compactStyle(ws.textMuted);
    return ListView(
      padding: const .all(WsMetrics.space6),
      children: [
        Text(
          'General',
          style: Theme.of(context).textTheme.titleMedium
              ?.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        const SizedBox(height: WsMetrics.space4),
        ?widget.notifications,
        ?widget.spelling,
        Row(
          crossAxisAlignment: .start,
          children: [
            SizedBox(width: 160, child: Text('Workspace name', style: label)),
            Flexible(
              child: SizedBox(
                width: 320,
                child: TextField(
                  key: const Key('settings workspace name'),
                  controller: name.controller,
                  focusNode: nameFocus,
                  onSubmitted: (_) => name.write(),
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        Row(
          crossAxisAlignment: .start,
          children: [
            SizedBox(width: 160, child: Text('Icon', style: label)),
            Flexible(
              child: SizedBox(
                width: 320,
                child: ValueListenableBuilder(
                  valueListenable: _state.named,
                  builder: (context, named, _) => WorkspaceIconPicker(
                    dir: widget.dir,
                    name: named.name,
                    icon: named.icon,
                    onPick: (icon) => _state.setWorkspaceIcon(icon).ignore(),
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
              onPressed: _newArea,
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
        const SizedBox(height: WsMetrics.space6),
        ?widget.licenses,
      ],
    );
  }
}

class const _AreaRow({
  required final WorkspaceState state,
  required final BridgeArea area,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: .merge([state.pages(area.id), state.sources(area.id)]),
      builder: (context, _) => Container(
        height: 40,
        decoration: ruledBox(ws),
        child: Row(
          children: [
            Expanded(child: Text(area.name)),
            Text(
              '${_count(state.pages(area.id).value.length, 'Page')}, '
              '${_count(state.sources(area.id).value.length, 'Source')}',
              style: compactStyle(ws.textMuted),
            ),
            Semantics(
              container: true,
              child: MenuButton<VoidCallback>(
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
                    onTap: () => choose(
                      () => unawaited(renameArea(context, state, area)),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
