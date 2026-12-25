import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/history.dart';
import '../rust/api/reader.dart';
import '../rust/api/versions.dart';
import '../rust/api/workspace.dart' show BridgeRowPage;
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'arrange_layout.dart' show narrowWidth;
import 'automations.dart' show DialogHeader;
import 'history_dialog.dart' show authorShown, whenOf;
import 'lookup.dart';
import 'page_view.dart';
import 'row_page.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'version_bar.dart';
import 'version_items.dart';
import 'version_list.dart';
import 'version_page.dart';
import 'version_values.dart';
import 'workspace_state.dart';

const _remembered = 'show changes';
const _off = 'off';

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
  _VersionRead? _read;
  BridgeVersion? _chosen;
  _Shown? _shown;
  var _showChanges = true;
  var _listOpen = false;
  int _reads = 0;
  int _listings = 0;
  Future<void>? _restoring;

  WorkspaceState get _state => widget.state;

  List<BridgeVersion> get _versions => _read?.versions ?? const [];

  final _noStep = ValueNotifier(0);

  final _root = FocusNode(debugLabel: 'Page history');

  String? get _area => _state.areaOfPage(widget.page);

  BridgeRowPage? get _row => _state.rowPages[widget.page];

  String get _title => titled(_state.titleOf(widget.page));

  @override
  void initState() {
    super.initState();
    unawaited(_recall());
    unawaited(_readVersions());
    afterBuild(_root.requestFocus);
  }

  @override
  void dispose() {
    unawaited(_close(_shown));
    _read?.dispose();
    _root.dispose();
    _noStep.dispose();
    super.dispose();
  }

  Future<void> _close(_Shown? shown) async {
    if (shown == null) return;
    await WidgetsBinding.instance.endOfFrame;
    shown.step.dispose();
    for (final preview in [shown.preview, ?shown.before]) {
      await preview.dispose();
      preview.workspace.dispose();
    }
  }

  Future<void> _recall() async {
    try {
      final kept = await _state.workspace.remembered(key: _remembered);
      if (mounted && kept == _off) setState(() => _showChanges = false);
    } on Object catch (_) {}
  }

  void _setShowChanges(bool on) {
    setState(() => _showChanges = on);
    _state.workspace.remember(key: _remembered, value: on ? '' : _off).ignore();
  }

  Future<WorkspaceState> _previewOf(String version) async {
    final workspace = await _state.workspace.preview(
      page: widget.page,
      to: version,
    );
    final preview = WorkspaceState(workspace, weekBegins: _state.weekBegins);
    await preview.start(show: false);
    if (_row case final row?) await preview.rowPages.read(row.table, row.row);
    return preview;
  }

  Future<String> _restoringTells(BridgeVersion version) async {
    final marks = await _state.workspace.versionMarks(
      page: widget.page,
      to: version.after,
    );
    final told = <String>[
      if (marks.leaving > 0)
        'removes ${counted(marks.leaving, 'Block')} added since',
    ];
    for (final table in marks.tables) {
      final name = _state.tables.value.byId(table)?.name;
      if (name == null) continue;
      final shown = await _state.read(
        query(.tableViews, block: table, limit: 50),
      );
      final others = shown.shown
          .map((place) => place.page)
          .where((page) => page != widget.page)
          .toSet()
          .length;
      if (others > 0) {
        told.add('changes “$name” on ${counted(others, 'other Page')} too');
      }
    }
    return told.isEmpty ? '' : 'Restoring ${joinedWithAnd(told)}';
  }

  Future<void> _readVersions() async {
    final listing = ++_listings;
    try {
      if (_area == null) await _state.rowPages.find(widget.page);
      if (!mounted || listing != _listings) return;
      final shown = _versions.length;
      final read = _VersionRead(
        _state.workspace.versionsReader(page: widget.page),
      );
      do {
        await read.next();
      } while (read.more && read.versions.length < shown);
      if (!mounted || listing != _listings) {
        read.dispose();
        return;
      }
      _read?.dispose();
      setState(() => _read = read);
      if (_versions.firstOrNull case final newest?) await _choose(newest);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<void> _readOn(_VersionRead read) async {
    try {
      await read.next();
      if (mounted) setState(() {});
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<int?> _countVersions(bool Function() wanted) async {
    final (workspace, page) = (_state.workspace, widget.page);
    await _restoring;
    final read = _VersionRead(workspace.versionsReader(page: page));
    try {
      while (read.more) {
        if (!wanted()) return null;
        await read.next();
      }
      return read.versions.length;
    } finally {
      read.dispose();
    }
  }

  Future<void> _choose(BridgeVersion version) async {
    final read = ++_reads;
    setState(() {
      _chosen = version;
      _listOpen = false;
    });
    try {
      final changes = await _state.workspace.versionChanges(
        page: widget.page,
        to: version.after,
      );
      final restoring = version == _versions.firstOrNull
          ? ''
          : await _restoringTells(version);
      final preview = await _previewOf(version.after);
      final removed = changes.parts.any(
        (part) => part.change == .removed && part.block != null,
      );
      final shown = _Shown(
        version,
        VersionItems(changes),
        restoring,
        preview,
        before: switch (changes.before) {
          final before? when removed => await _previewOf(before.after),
          _ => null,
        },
      );
      if (!mounted || read != _reads) return await _close(shown);
      final old = _shown;
      setState(() => _shown = shown);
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
      final Future<BridgeLeft?> change = fields
          ? _state
                .edited(_state.workspace.restoreFields(page: page, to: to))
                .then((_) => null)
          : _state.edited(_state.workspace.restore(page: page, to: to));
      _restoring = change.then((_) {}, onError: (Object _) {});
      _state.tellLeft(await change);
    } on Object catch (error) {
      _state.report('Liquid did not restore this version: $error');
      return;
    }
    await _readVersions();
  }

  Future<void> _purge() async {
    final title = 'Delete the earlier versions of “$_title”?';
    var asking = true;
    final counted = _countVersions(() => asking);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => LoadedDialog(
        onError: _state.readFailed,
        title: title,
        load: counted,
        settle: (count) => count == null ? false : null,
        builder: (context, count) => DangerDialog(
          title: title,
          action: 'Delete earlier versions',
          children: [
            Text(
              'The Page stays as it is now. Its $count '
              '${count == 1 ? 'version' : 'versions'}, and everything '
              'only they still hold, such as deleted text, leave this device '
              'for good. History keeps its entries without their content, and '
              'none of them can be reverted afterwards. Tables it shows keep '
              'their own versions; delete those in their menu.',
              style: DangerDialog.text(context),
            ),
          ],
        ),
      ),
    );
    asking = false;
    if (confirmed != true || !mounted) return;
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
                  child: LayoutBuilder(
                    builder: (context, box) {
                      final narrow = box.maxWidth < narrowWidth;
                      final shown = Column(
                        crossAxisAlignment: .stretch,
                        children: [
                          _bar(context, narrow: narrow),
                          Expanded(
                            child: narrow && _listOpen
                                ? _list(context)
                                : _content(context),
                          ),
                        ],
                      );
                      if (narrow) return shown;
                      return Row(
                        crossAxisAlignment: .stretch,
                        children: [
                          Expanded(child: shown),
                          VerticalDivider(width: 1, color: ws.border),
                          SizedBox(width: 300, child: _list(context)),
                        ],
                      );
                    },
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _bar(BuildContext context, {required bool narrow}) {
    final (chosen, shown) = (_chosen, _shown);
    final current = chosen == _versions.firstOrNull;
    final changes = shown?.items.changes;
    final reason = switch (changes) {
      null => 'Wait until this version is shown',
      BridgeVersionChanges(deleted: true) =>
        'Earlier versions were deleted: there is none to compare with',
      BridgeVersionChanges(before: null) =>
        'The first version: there is none before it to compare with',
      _ => null,
    };
    final on = _showChanges && reason == null;
    final compared = [
      if (changes != null && reason != null) reason,
      if (changes?.before case final before? when on)
        'Compared with ${_when(before)}',
      if (changes != null && changes.named.isNotEmpty && !current)
        'calculated values show today’s results',
    ].join(' · ');
    return VersionBar(
      narrow: narrow,
      name: chosen == null
          ? Text('No versions yet', style: compactStyle(context.ws.textMuted))
          : VersionName(
              current ? 'Current version' : _when(chosen),
              by: _by(context, chosen),
            ),
      onVersions: () => setState(() => _listOpen = !_listOpen),
      on: on,
      offReason: reason,
      onShowChanges: _setShowChanges,
      steps: on ? shown!.items.steps : 0,
      step: shown?.step ?? _noStep,
      compared: compared.isEmpty ? 'Read-only' : capitalized(compared),
      restoring: shown?.restoring ?? '',
      onRestore: chosen == null || current || chosen != shown?.version
          ? null
          : () => unawaited(_restore(chosen)),
      restoreReason: chosen == null
          ? 'There is no version to restore'
          : current
          ? 'This is the current version'
          : 'Wait until this version is shown',
    );
  }

  Widget _content(BuildContext context) {
    final (shown, area, row) = (_shown, _area, _row);
    if (shown == null || area == null) return const SizedBox.shrink();
    final _Shown(:version, :items, :preview, :before, :step) = shown;
    final changes = items.changes;
    final titledBy = switch (changes.titledBy) {
      final actor? => authorShown(context, _state, actor, widget.agents).$1,
      null => null,
    };
    return VersionValues(
      at: version.at.toInt(),
      named: {
        for (final BridgeNamedFormula(:formula, :named) in changes.named)
          formula: named,
      },
      earlier: (formula) => _state.workspace.earlierResult(
        page: widget.page,
        to: version.after,
        formula: formula,
      ),
      child: _showChanges && changes.before != null
          ? VersionPage(
              key: ObjectKey(items),
              state: preview,
              before: before,
              page: widget.page,
              items: items,
              step: step,
              titledBy: titledBy,
              agents: widget.agents,
              rows: (table) => _state.workspace.versionRows(
                page: widget.page,
                to: version.after,
                table: table,
              ),
            )
          : ExcludeFocus(
              child: row == null
                  ? WorkspacePage(
                      key: ObjectKey(preview),
                      state: preview,
                      open: OpenPage(area, widget.page),
                      version: true,
                      agents: widget.agents,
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
                    ),
            ),
    );
  }

  (String, Color) _by(BuildContext context, BridgeVersion version) =>
      authorShown(context, _state, version.actor, widget.agents);

  String _when(BridgeVersion version) => whenOf(version.at.toInt());

  Widget _list(BuildContext context) {
    final (read, versions, chosen) = (_read, _versions, _chosen);
    return VersionList(
      key: const Key('page versions'),
      title: 'Versions of $_title',
      length: versions.length,
      entry: (index) {
        final version = versions[index];
        final (who, color) = _by(context, version);
        return (time: _when(version), who: who, color: color, note: '');
      },
      chosen: chosen == null ? null : versions.indexOf(chosen),
      onChoose: (index) => unawaited(_choose(versions[index])),
      onMore: read != null && read.more ? () => unawaited(_readOn(read)) : null,
    );
  }
}

class _Shown(
  final BridgeVersion version,
  final VersionItems items,
  final String restoring,
  final WorkspaceState preview, {
  required final WorkspaceState? before,
}) {
  final step = ValueNotifier(0);
}

class _VersionRead(final BridgeReader _reader) {
  var versions = const <BridgeVersion>[];
  var more = true;
  Future<void>? _next;

  Future<void> next() => _next ??= _read().whenComplete(() => _next = null);

  Future<void> _read() async {
    final part = await _reader.read();
    versions = [...versions, ...part.versions];
    more = part.more;
  }

  void dispose() => _reader.dispose();
}
