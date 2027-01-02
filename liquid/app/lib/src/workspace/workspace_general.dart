import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../rust/api/workspace.dart';
import '../setting_text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
import 'pending_values.dart';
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
  final name = await _askName(context, 'Rename area', area.name);
  if (name != null) await storeAreaName(state, area.id, name);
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
  final name = await _askName(context, 'Rename Table', table.name);
  if (name == null) return;
  state.apply(mutation(.renameDatabase, block: table.id, text: name)).ignore();
}

Future<void> renamePage(
  BuildContext context,
  WorkspaceState state,
  BridgePage page,
) async {
  final pending = state.pendingValues;
  var version = pending.version(page);
  final draft = UnsentText(draftAt(page.id, view: 'dialog'), '');
  await askText(
    context,
    title: 'Rename page',
    action: 'Rename',
    before: page.title,
    send: (title) async {
      try {
        await state.rename(page.id, title, version: version);
      } on Object catch (error) {
        pending.keep(
          draft
            ..text = title
            ..refusal = '$error',
        );
        if (state.areaOfPage(page.id) case final area?) {
          await state.readPages(area);
          version = pending.latest;
        }
        rethrow;
      }
    },
  );
  if (draft.refusal != null) pending.discardDraft(draft);
}

Future<String?> _askName(BuildContext context, String title, String name) =>
    askText(context, title: title, action: 'Rename', before: name);

const workspaceTexts = [
  SettingText('Workspace name', ''),
  SettingText('Icon', ''),
];

class const WorkspaceGeneralPane({
  super.key,
  required final WorkspaceState state,
  final String dir = 'Workspace',
  final Widget? notifications,
  final Widget? spelling,
  final Widget? licenses,
}) extends StatelessWidget {
  void _newArea(BuildContext context) {
    final id = newId();
    unawaited(
      state
          .createArea('New area', id: id)
          .then<void>(
            (_) {},
            onError: (Object error) =>
                state.report('Liquid did not add an area: $error'),
          ),
    );
    unawaited(renameArea(context, state, BridgeArea(id: id, name: 'New area')));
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
        ?notifications,
        ?spelling,
        Row(
          crossAxisAlignment: .start,
          children: [
            ExcludeSemantics(
              child: SizedBox(
                width: 160,
                child: Text('Workspace name', style: label),
              ),
            ),
            Flexible(
              child: SizedBox(
                width: 320,
                child: ValueListenableBuilder(
                  valueListenable: state.named,
                  builder: (context, named, _) => NameField(
                    field: const Key('settings workspace name'),
                    label: 'Workspace name',
                    owner: state,
                    stored: named.name,
                    rename: (_, name) => state.renameWorkspace(name),
                    decoration: const InputDecoration(),
                  ),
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
                  valueListenable: state.named,
                  builder: (context, named, _) => WorkspaceIconPicker(
                    dir: dir,
                    name: named.name,
                    icon: named.icon,
                    onPick: (icon) => state.setWorkspaceIcon(icon).ignore(),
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
              onPressed: () => _newArea(context),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space2),
        ValueListenableBuilder(
          valueListenable: state.areas,
          builder: (context, areas, _) => Column(
            children: [
              for (final area in areas) _AreaRow(state: state, area: area),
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
        ?licenses,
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
