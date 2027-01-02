import 'dart:async';

import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../confirm.dart';
import '../controls.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/light_seam.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';
import '../session/agents_state.dart' show HostAgent;
import 'history_words.dart' show actorName, whenOf;
import 'workspace_state.dart';

mixin AppSummary<T extends StatefulWidget> on State<T> {
  BridgeApp? summary;
  bool? lastView;
  Object? _failure;
  int _reads = 0;

  Future<(BridgeApp, bool?)> readSummary();

  Future<void> loadSummary() async {
    final read = ++_reads;
    try {
      final result = await readSummary();
      if (!mounted || read != _reads) return;
      setState(() {
        summary = result.$1;
        lastView = result.$2;
        _failure = null;
      });
    } on Object catch (error) {
      if (!mounted || read != _reads) return;
      setState(() {
        _failure = error;
        lastView = null;
      });
    }
  }

  Widget? get summaryWarning => _failure == null
      ? null
      : retryNotice(
          'Liquid could not read this App. Draft and version information may be out of date. $_failure',
          loadSummary,
        );
}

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

String _lostNote(BridgeAppDrops drops) =>
    'This would drop ${drops.lost.join(', ')}.';

Future<void> applyAppVersion(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required String block,
  required int version,
  required String id,
  bool restore = false,
}) => showDialog<void>(
  context: context,
  builder: (_) => _VersionDialog(
    title: restore ? 'Restore v$version?' : 'Apply as v$version?',
    action: restore ? 'Restore' : 'Apply as v$version',
    open: state.open,
    read: () => state.workspace.appDrops(
      page: page,
      block: block,
      version: restore ? id : null,
    ),
    send: (drops) => state.apply(
      mutation(
        restore ? .restoreAppVersion : .applyAppDraft,
        page: page,
        block: block,
        id: id,
        version: version,
        confirm: drops.lost.isNotEmpty,
        named: [drops.mark],
      ),
    ),
  ),
);

class const _VersionDialog({
  required final String title,
  required final String action,
  required final Listenable open,
  required final Future<BridgeAppDrops> Function() read,
  required final Future<BridgeApplied> Function(BridgeAppDrops drops) send,
}) extends StatefulWidget {
  @override
  State<_VersionDialog> createState() => _VersionDialogState();
}

class _VersionDialogState() extends State<_VersionDialog> {
  late var _drops = _read();
  var _sending = false;
  var _changed = false;

  @override
  void initState() {
    super.initState();
    widget.open.addListener(_close);
  }

  @override
  void dispose() {
    widget.open.removeListener(_close);
    super.dispose();
  }

  Object? _failure;

  Future<BridgeAppDrops?> _assess() async {
    try {
      return await widget.read();
    } on Object catch (error) {
      _failure = error;
      return null;
    }
  }

  Future<BridgeAppDrops?> _read() async {
    final drops = await _assess();
    if (drops == null) return null;
    if (drops.lost.isEmpty &&
        mounted &&
        (ModalRoute.of(context)?.isCurrent ?? false)) {
      setState(() => _sending = true);
      return _send(drops);
    }
    return drops;
  }

  void _close() {
    final route = ModalRoute.of(context);
    if (route == null || !route.isActive) return;
    if (route.isCurrent) {
      Navigator.of(context).pop();
    } else {
      Navigator.of(context).removeRoute(route);
    }
  }

  Future<BridgeAppDrops?> _send(BridgeAppDrops drops) async {
    _sending = true;
    try {
      while (mounted) {
        final BridgeApplied done;
        try {
          done = await widget.send(drops);
        } on Object {
          break;
        }
        if (done.action.isNotEmpty || !mounted) break;
        final now = await _assess();
        if (now == null) return null;
        if (now.mark == drops.mark) break;
        _changed = true;
        if (now.lost.isNotEmpty) return now;
        drops = now;
      }
    } finally {
      _sending = false;
    }
    if (mounted) _close();
    return drops;
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _drops,
    builder: (context, read) {
      final done = read.connectionState == .done;
      final drops = done ? read.data : null;
      void send() {
        if (_sending || !(ModalRoute.of(context)?.isCurrent ?? false)) return;
        setState(() {
          _drops = _send(drops!);
        });
      }

      return ActionDialog(
        title: widget.title,
        dismissible: !_sending,
        dismissReason: 'Wait until it is done',
        dismiss: 'Cancel',
        actions: [
          if (done && drops == null)
            SecondaryButton(
              label: 'Retry',
              onPressed: () => setState(() {
                _drops = _read();
              }),
            ),
          if (drops != null)
            if (drops.lost.isEmpty)
              PrimaryButton(label: widget.action, onPressed: send)
            else
              DangerButton(label: widget.action, onPressed: send),
        ],
        children: [
          if (done && drops == null)
            WarningNotice(
              'Liquid could not check what would be lost. The version was not applied. $_failure',
              danger: true,
            ),
          if (drops != null && _changed)
            const Text('What would be lost has changed since you looked.'),
          if (drops != null && drops.lost.isNotEmpty)
            Text(_lostNote(drops), style: DangerDialog.text(context))
          else if (!done)
            const LoadingRow(),
        ],
      );
    },
  );
}

Future<void> discardDraft(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required String block,
  required String draft,
}) async {
  final discard = await confirmDanger(
    context,
    title: 'Discard the draft?',
    action: 'Discard draft',
    text: 'Its changes go. The App keeps running as it does now.',
  );
  if (!discard) return;
  await state
      .apply(mutation(.discardAppDraft, page: page, block: block, id: draft))
      .then((_) {}, onError: (Object _) {});
}

String connectionLine(BridgeDraftConnection connection) {
  final table = connection.table;
  return table == null
      ? 'Disconnects ${connection.alias}'
      : 'Connects ${connection.alias} → $table';
}

class const AppDraftRow({
  super.key,
  final String? title,
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  required final String page,
  required final String block,
  required final BridgeAppDraft draft,
  required final int next,
  required final VoidCallback onReview,
  final VoidCallback? onChanged,
}) extends StatelessWidget {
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
        padding: const .symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space3,
        ),
        decoration: BoxDecoration(
          color: ws.subtle,
          borderRadius: .circular(WsMetrics.radius),
        ),
        child: Row(
          spacing: WsMetrics.space4,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: .start,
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
                        child: AddressedText(
                          check == null ? who : '$who · checked',
                          style: TextStyle(fontWeight: WsMetrics.fwMedium),
                        ),
                      ),
                    ],
                  ),
                  if (check != null)
                    Padding(
                      padding: const .only(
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
                      padding: const .only(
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
                  () => discardDraft(
                    context,
                    state,
                    page: page,
                    block: block,
                    draft: draft.content,
                  ),
                ),
              ),
            ),
            PrimaryButton(
              label: 'Apply as v$next',
              onPressed: check == null
                  ? null
                  : () => unawaited(
                      _settle(
                        () => applyAppVersion(
                          context,
                          state,
                          page: page,
                          block: block,
                          version: next,
                          id: draft.content,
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

class const AppVersionsView({
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  super.key,
  required final List<BridgeAppVersion> versions,
  required final ValueChanged<BridgeAppVersion> onRestore,
}) extends StatefulWidget {
  @override
  State<AppVersionsView> createState() => _AppVersionsViewState();
}

class _AppVersionsViewState() extends State<AppVersionsView> {
  int? _hovered;
  int? _focused;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = appType(
      WsMetrics.fsCompact,
      WsMetrics.lhCompact,
      color: ws.textMuted,
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const .symmetric(vertical: WsMetrics.space2),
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
          ActionRegion(
            onHover: (over) {
              if (over || _hovered == index) {
                setState(() => _hovered = over ? index : null);
              }
            },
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
                        version.at == 0 ? '' : whenOf(version.at),
                        style: muted,
                      ),
                    ),
                    SizedBox(
                      width: WsMetrics.widthAuthor,
                      child: AddressedText(
                        version.author == null
                            ? ''
                            : actorName(
                                widget.state,
                                version.author!,
                                widget.agents,
                              ),
                        maxLines: 1,
                        overflow: .ellipsis,
                      ),
                    ),
                    Expanded(child: OneLine(version.summary, null)),
                    if (version.inUse)
                      Container(
                        padding: const .symmetric(horizontal: WsMetrics.space2),
                        decoration: BoxDecoration(
                          color: ws.accentSubtle,
                          borderRadius: .circular(WsMetrics.radius),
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
          padding: const .only(top: WsMetrics.space3),
          child: Text(
            'Restoring keeps the data. Liquid asks first if a version would drop any.',
            style: muted,
          ),
        ),
      ],
    );
  }
}
