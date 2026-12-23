import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../rust/api/history.dart';
import '../rust/api/workspace.dart' show BridgeRowPage;
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import 'confirm_danger.dart';
import 'history_dialog.dart' show actorName, dayOf;
import 'lookup.dart';
import 'page_view.dart';
import 'row_page.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'workspace_state.dart';
import '../format.dart';

class const PageHistoryDialog({
  super.key,
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  required final String page,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<PageHistoryDialog> createState() => _PageHistoryDialogState();
}

class _PageHistoryDialogState() extends State<PageHistoryDialog> {
  List<BridgeVersion> _versions = const [];
  BridgeVersion? _chosen;
  WorkspaceState? _preview;
  BridgeVersion? _loaded;
  BridgeVersionMarks? _marks;
  Map<String, int> _elsewhere = const {};
  int _reads = 0;

  WorkspaceState get _state => widget.state;

  final _root = FocusNode(debugLabel: 'Page history');

  String? get _area => _state.areaOfPage(widget.page);

  BridgeRowPage? get _row => _state.rowPages[widget.page];

  String get _title => titled(_state.titleOf(widget.page));

  @override
  void initState() {
    super.initState();
    unawaited(_readVersions());
    afterBuild(_root.requestFocus);
  }

  @override
  void dispose() {
    unawaited(_close(_preview));
    _root.dispose();
    super.dispose();
  }

  Future<void> _close(WorkspaceState? preview) async {
    if (preview == null) return;
    await WidgetsBinding.instance.endOfFrame;
    await preview.dispose();
    preview.workspace.dispose();
  }

  Future<void> _readVersions() async {
    try {
      if (_area == null) await _state.rowPages.find(widget.page);
      final versions = await _state.workspace.versions(page: widget.page);
      if (!mounted) return;
      setState(() => _versions = versions);
      if (versions.firstOrNull case final newest?) await _choose(newest);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<void> _choose(BridgeVersion version) async {
    final read = ++_reads;
    setState(() => _chosen = version);
    try {
      final workspace = await _state.workspace.preview(
        page: widget.page,
        to: version.after,
      );
      final preview = WorkspaceState(workspace);
      await preview.start(show: false);
      if (_row case final row?) await preview.rowPages.read(row.table, row.row);
      final current = version == _versions.firstOrNull;
      final marks = current
          ? null
          : await _state.workspace.versionMarks(
              page: widget.page,
              to: version.after,
            );
      final elsewhere = <String, int>{};
      for (final block in marks?.changing ?? const <String>[]) {
        if (_state.tables.value.byId(block) == null) continue;
        final shown = await _state.read(
          query(.tableViews, block: block, limit: 50),
        );
        final others = shown.shown
            .where((place) => place.page != widget.page)
            .map((place) => place.page)
            .toSet()
            .length;
        if (others > 0) elsewhere[block] = others;
      }
      if (!mounted || read != _reads) {
        await _close(preview);
        return;
      }
      final old = _preview;
      setState(() {
        _preview = preview;
        _loaded = version;
        _marks = marks;
        _elsewhere = elsewhere;
      });
      await _close(old);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<bool?> _restoresFields(BridgeVersion version) async {
    if (_row == null) return false;
    const title = 'Restore the text or the fields?';
    return showDialog<bool>(
      context: context,
      builder: (_) => LoadedDialog(
        onError: _state.readFailed,
        title: title,
        load: _state.workspace.rowVersion(page: widget.page, to: version.after),
        settle: (differs) =>
            differs.fields && differs.text ? null : differs.fields,
        builder: (context, _) => ActionDialog(
          title: title,
          actions: [
            PrimaryButton(
              label: 'Restore text',
              shortcut: '⏎',
              onPressed: () => Navigator.of(context).pop(false),
            ),
            SecondaryButton(
              label: 'Restore fields',
              onPressed: () => Navigator.of(context).pop(true),
            ),
          ],
          children: [
            Text(
              'Both have changed since this version. The other stays as it is.',
              style: DangerDialog.text(context),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _restore(BridgeVersion version) async {
    try {
      final fields = await _restoresFields(version);
      if (fields == null) return;
      final (page, to) = (widget.page, version.after);
      if (fields) {
        await _state.edited(_state.workspace.restoreFields(page: page, to: to));
      } else {
        _state.tellLeft(
          await _state.edited(_state.workspace.restore(page: page, to: to)),
        );
      }
    } on Object catch (error) {
      _state.report('Liquid did not restore this version: $error');
      return;
    }
    await _readVersions();
  }

  Future<void> _purge() async {
    final confirmed = await confirmDanger(
      context,
      title: 'Delete the earlier versions of “$_title”?',
      action: 'Delete earlier versions',
      text:
          'The Page stays as it is now. Its ${_versions.length} '
          '${_versions.length == 1 ? 'version' : 'versions'}, and everything '
          'only they still hold, such as deleted text, leave this device '
          'for good. History keeps its entries without their content, and '
          'none of them can be reverted afterwards. Tables it shows keep '
          'their own versions; delete those in their menu.',
    );
    if (!confirmed || !mounted) return;
    await _state.purge('the earlier versions', page: widget.page);
    await _readVersions();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LargeDialog(
      onClose: widget.onClose,
      child: Focus(
        focusNode: _root,
        child: FloatingPanel(
          key: const Key('page history'),
          width: 1080,
          constraints: const .tightFor(height: 680),
          child: Material(
            type: .transparency,
            child: Column(
              crossAxisAlignment: .stretch,
              children: [
                DialogHeader(
                  title: Text.rich(
                    TextSpan(
                      text: 'Page history ',
                      children: [
                        TextSpan(
                          text: '· $_title',
                          style: TextStyle(
                            fontWeight: WsMetrics.fwRegular,
                            color: ws.textMuted,
                          ),
                        ),
                      ],
                    ),
                  ),
                  actions: [
                    MoreMenu(
                      key: const Key('page history actions'),
                      items: [
                        (
                          LucideIcons.trash,
                          'Delete earlier versions…',
                          () => unawaited(_purge()),
                        ),
                      ],
                    ),
                  ],
                  onClose: widget.onClose,
                ),
                Expanded(
                  child: Row(
                    crossAxisAlignment: .stretch,
                    children: [
                      Expanded(child: _shown(context)),
                      VerticalDivider(width: 1, color: ws.border),
                      SizedBox(width: 300, child: _list(context)),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _shown(BuildContext context) {
    final ws = context.ws;
    final chosen = _chosen;
    final preview = _preview;
    final area = _area;
    final row = _row;
    final current = chosen == _versions.firstOrNull;
    final restoreReason = chosen == null
        ? 'There is no version to restore'
        : current
        ? 'This is the current version'
        : 'Wait until this version is shown';
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: 44,
          padding: const .symmetric(horizontal: WsMetrics.space5),
          color: ws.subtle,
          child: Row(
            children: [
              Expanded(
                child: Text(
                  chosen == null
                      ? 'No versions yet'
                      : current
                      ? 'The current version · read-only'
                      : [
                          'Version from ${_when(chosen)} · read-only',
                          if ((_marks?.leaving ?? 0) > 0)
                            'restoring removes ${_marks!.leaving} '
                                '${_marks!.leaving == 1 ? 'Block' : 'Blocks'} '
                                'added since',
                        ].join(' · '),
                  style: compactStyle(ws.textMuted),
                ),
              ),
              PrimaryButton(
                label: 'Restore version',
                onPressed: chosen == null || current || chosen != _loaded
                    ? null
                    : () => unawaited(_restore(chosen)),
                disabledReason: restoreReason,
              ),
            ],
          ),
        ),
        Expanded(
          child: preview == null || area == null
              ? const SizedBox.shrink()
              : ExcludeFocus(
                  child: row == null
                      ? WorkspacePage(
                          key: ObjectKey(preview),
                          state: preview,
                          open: OpenPage(area, widget.page),
                          version: true,
                          agents: widget.agents,
                          marks: _marks,
                          shownElsewhere: _elsewhere,
                        )
                      : RowPage(
                          key: ObjectKey(preview),
                          state: preview,
                          open: .rowPage(
                            area,
                            widget.page,
                            table: row.table,
                            row: row.row,
                          ),
                          version: true,
                          agents: widget.agents,
                          marks: _marks,
                          shownElsewhere: _elsewhere,
                        ),
                ),
        ),
      ],
    );
  }

  String _when(BridgeVersion version) {
    final at = DateTime.fromMillisecondsSinceEpoch(version.at.toInt());
    return '${dayOf(at, .now())} ${formatClock(at)}';
  }

  Widget _list(BuildContext context) {
    final ws = context.ws;
    return ListView(
      padding: const .all(WsMetrics.space3),
      children: [
        Padding(
          padding: const .fromLTRB(
            WsMetrics.space2,
            0,
            WsMetrics.space2,
            WsMetrics.space2,
          ),
          child: Text('Versions of $_title', style: smallStyle(ws.textFaint)),
        ),
        for (final version in _versions)
          InkWell(
            borderRadius: .circular(WsMetrics.radius),
            onTap: () => unawaited(_choose(version)),
            child: Container(
              padding: const .symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space2,
              ),
              decoration: roundedBox(version == _chosen ? ws.selected : null),
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(_when(version)),
                  Text(
                    version.savePoint
                        ? 'Save point'
                        : actorName(_state, version.actor, widget.agents),
                    style: smallStyle(ws.textFaint),
                  ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}
