import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/light_seam.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';
import 'table_cells.dart';
import '../session/agents_state.dart' show HostAgent;
import 'history_dialog.dart' show actorName;
import 'workspace_state.dart';
import '../format.dart';

String draftWriter(
  WorkspaceState state,
  BridgeAppDraft draft,
  List<HostAgent> agents,
) => switch (draft.author) {
  null => 'Tide',
  final author => actorName(state, author, agents),
};

SeamChange? draftChange(BridgeAppDraft? draft) {
  if (draft == null || draft.author?.kind == .person) return null;
  var print = 0xcbf29ce484222325;
  for (final text in [
    for (final file in draft.files) ...[file.path, file.text],
    for (final connection in draft.connections) connectionLine(connection),
  ]) {
    for (final unit in [...text.codeUnits, 0xffff]) {
      print = (print ^ unit) * 0x100000001b3;
    }
  }
  return (id: print.toRadixString(16), at: null);
}

int nextAppVersion(List<BridgeAppVersion> versions) =>
    1 +
    versions.fold(
      0,
      (last, version) => version.number > last ? version.number : last,
    );

String _lostNote(List<String> drops) => 'This would drop ${drops.join(', ')}.';

Future<String?> _sent(WorkspaceState state, BridgeMutation change) async {
  try {
    await state.apply(change);
    return null;
  } on Object catch (error) {
    return '$error';
  }
}

Future<List<String>?> _confirmDrops(
  BuildContext context,
  WorkspaceState state, {
  required String title,
  required String action,
  required Future<List<String>> load,
}) => showDialog<List<String>>(
  context: context,
  builder: (_) => LoadedDialog(
    onError: state.readFailed,
    title: title,
    load: load,
    settle: (drops) => drops.isEmpty ? drops : null,
    builder: (context, drops) => ActionDialog(
      title: title,
      cancelled: false,
      actions: [
        DangerButton(
          label: action,
          onPressed: () => Navigator.of(context).pop(drops),
        ),
      ],
      children: [Text(_lostNote(drops), style: DangerDialog.text(context))],
    ),
  ),
);

Future<void> applyDraft(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required String block,
  required BridgeAppDraft draft,
  required int version,
}) async {
  final drops = await _confirmDrops(
    context,
    state,
    title: 'Apply as v$version?',
    action: 'Apply as v$version',
    load: state.workspace.appDrops(page: page, block: block),
  );
  if (drops == null) return;
  await _sent(
    state,
    mutation(
      BridgeMutationKind.applyAppDraft,
      page: page,
      block: block,
      version: version,
      confirm: drops.isNotEmpty,
    ),
  );
}

Future<void> discardDraft(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required String block,
}) async {
  final discard = await showDialog<bool>(
    context: context,
    builder: (context) => DangerDialog(
      title: 'Discard the draft?',
      action: 'Discard draft',
      children: [
        Text(
          'Its changes go. The App keeps running as it does now.',
          style: DangerDialog.text(context),
        ),
      ],
    ),
  );
  if (discard != true) return;
  await _sent(
    state,
    mutation(BridgeMutationKind.discardAppDraft, page: page, block: block),
  );
}

Future<void> restoreVersion(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required String block,
  required BridgeAppVersion version,
}) async {
  final drops = await _confirmDrops(
    context,
    state,
    title: 'Restore v${version.number}?',
    action: 'Restore',
    load: state.workspace.appDrops(
      page: page,
      block: block,
      version: version.number,
    ),
  );
  if (drops == null) return;
  await _sent(
    state,
    mutation(
      BridgeMutationKind.restoreAppVersion,
      page: page,
      block: block,
      version: version.number,
      confirm: drops.isNotEmpty,
    ),
  );
}

String connectionLine(BridgeDraftConnection connection) {
  final table = connection.table;
  return table == null
      ? 'Disconnects ${connection.alias}'
      : 'Connects ${connection.alias} → $table';
}

class AppDraftRow extends StatelessWidget {
  const AppDraftRow({
    super.key,
    this.title,
    required this.state,
    required this.agents,
    required this.page,
    required this.block,
    required this.draft,
    required this.next,
    required this.onReview,
    this.onChanged,
  });

  final String? title;
  final WorkspaceState state;
  final List<HostAgent> agents;
  final String page;
  final String block;
  final BridgeAppDraft draft;
  final int next;
  final VoidCallback onReview;
  final VoidCallback? onChanged;

  Future<void> _settle(Future<void> Function() change) async {
    await change();
    onChanged?.call();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final check = draft.check;
    final who = title ?? 'Draft by ${draftWriter(state, draft, agents)}';
    return LightSeam(
      lights: state.seamLights,
      change: draftChange(draft),
      child: Container(
        key: const Key('app draft'),
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space3,
        ),
        decoration: BoxDecoration(
          color: ws.subtle,
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        child: Row(
          spacing: WsMetrics.space4,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      if (check != null)
                        Icon(
                          LucideIcons.checkCircle,
                          size: WsMetrics.iconMd,
                          color: ws.success,
                        ),
                      Flexible(
                        child: Text(
                          check == null ? who : '$who · checked',
                          style: TextStyle(fontWeight: WsMetrics.fwMedium),
                        ),
                      ),
                    ],
                  ),
                  if (check != null)
                    Padding(
                      padding: const EdgeInsets.only(
                        left: WsMetrics.iconMd + WsMetrics.space2,
                      ),
                      child: Text(
                        check,
                        style: appType(
                          WsMetrics.fsSmall,
                          WsMetrics.lhSmall,
                          color: ws.textMuted,
                        ),
                      ),
                    ),
                  for (final connection in draft.connections)
                    Padding(
                      key: Key('draft connection ${connection.alias}'),
                      padding: const EdgeInsets.only(
                        left: WsMetrics.iconMd + WsMetrics.space2,
                      ),
                      child: Text(
                        connectionLine(connection),
                        style: appType(
                          WsMetrics.fsSmall,
                          WsMetrics.lhSmall,
                          color: ws.textMuted,
                        ),
                      ),
                    ),
                ],
              ),
            ),
            SecondaryButton(label: 'Review changes', onPressed: onReview),
            GhostButton(
              label: 'Discard',
              onPressed: () => unawaited(
                _settle(
                  () => discardDraft(context, state, page: page, block: block),
                ),
              ),
            ),
            PrimaryButton(
              label: 'Apply as v$next',
              onPressed: check == null
                  ? null
                  : () => unawaited(
                      _settle(
                        () => applyDraft(
                          context,
                          state,
                          page: page,
                          block: block,
                          draft: draft,
                          version: next,
                        ),
                      ),
                    ),
              disabledReason: check == null ? 'Check this draft first.' : null,
            ),
          ],
        ),
      ),
    );
  }
}

class AppVersionsView extends StatefulWidget {
  const AppVersionsView({
    required this.state,
    required this.agents,
    super.key,
    required this.versions,
    required this.onRestore,
  });

  final WorkspaceState state;
  final List<HostAgent> agents;
  final List<BridgeAppVersion> versions;
  final ValueChanged<BridgeAppVersion> onRestore;

  @override
  State<AppVersionsView> createState() => _AppVersionsViewState();
}

class _AppVersionsViewState extends State<AppVersionsView> {
  int? _hovered;
  int? _focused;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final locale = intlLocale(
      Localizations.localeOf(context),
      DateFormat.localeExists,
    );
    final muted = appType(
      WsMetrics.fsCompact,
      WsMetrics.lhCompact,
      color: ws.textMuted,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
          child: Row(
            children: [
              SizedBox(
                width: WsMetrics.widthVersion,
                child: Text('Version', style: muted),
              ),
              SizedBox(
                width: WsMetrics.widthTime,
                child: Text('Time', style: muted),
              ),
              SizedBox(
                width: WsMetrics.widthAuthor,
                child: Text('Author', style: muted),
              ),
              Expanded(child: Text('Summary', style: muted)),
            ],
          ),
        ),
        for (final (index, version) in widget.versions.indexed)
          MouseRegion(
            onEnter: (_) => setState(() => _hovered = index),
            onExit: (_) => setState(() => _hovered = null),
            child: Focus(
              onFocusChange: (focused) => setState(() {
                if (focused) {
                  _focused = index;
                } else if (_focused == index) {
                  _focused = null;
                }
              }),
              child: Container(
                height: WsMetrics.rowNav,
                color: _hovered == index || _focused == index ? ws.hover : null,
                child: Row(
                  children: [
                    SizedBox(
                      width: WsMetrics.widthVersion,
                      child: Text(
                        'v${version.number}',
                        style: TextStyle(fontWeight: WsMetrics.fwMedium),
                      ),
                    ),
                    SizedBox(
                      width: WsMetrics.widthTime,
                      child: Text(
                        version.at == 0
                            ? ''
                            : '${DateFormat.MMMd(locale).format(DateTime.fromMillisecondsSinceEpoch(version.at))} ${formatClockMs(version.at)}',
                        style: muted,
                      ),
                    ),
                    SizedBox(
                      width: WsMetrics.widthAuthor,
                      child: Text(
                        version.author == null
                            ? ''
                            : actorName(
                                widget.state,
                                version.author!,
                                widget.agents,
                              ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    Expanded(
                      child: Text(
                        version.summary,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    if (version.inUse)
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: WsMetrics.space2,
                        ),
                        decoration: BoxDecoration(
                          color: ws.accentSubtle,
                          borderRadius: BorderRadius.circular(WsMetrics.radius),
                        ),
                        child: Text(
                          'In use',
                          style: TextStyle(color: ws.accent),
                        ),
                      )
                    else if (_hovered == index || _focused == index)
                      SecondaryButton(
                        label: 'Restore',
                        onPressed: () => widget.onRestore(version),
                      ),
                  ],
                ),
              ),
            ),
          ),
        Padding(
          padding: const EdgeInsets.only(top: WsMetrics.space3),
          child: Text(
            'Restoring keeps the data. Liquid asks first if a version would drop any.',
            style: muted,
          ),
        ),
      ],
    );
  }
}
