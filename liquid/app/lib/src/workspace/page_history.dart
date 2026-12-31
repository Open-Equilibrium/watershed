import 'dart:async';

import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../after_build.dart';
import '../controls.dart';
import '../rust/api/history.dart';
import '../rust/api/reader.dart';
import '../rust/api/workspace.dart' show BridgeRowPage;
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import 'history_dialog.dart' show actorName, whenOf;
import 'lookup.dart';
import 'page_view.dart';
import 'row_page.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'workspace_state.dart';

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
  WorkspaceState? _preview;
  BridgeVersion? _loaded;
  String? _refused;
  BridgeVersionMarks? _marks;
  Map<String, int> _elsewhere = const {};
  int _reads = 0;
  int _listings = 0;
  Future<void>? _restoring;

  WorkspaceState get _state => widget.state;

  List<BridgeVersion> get _versions => _read?.versions ?? const [];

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
    _read?.dispose();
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
    setState(() => _chosen = version);
    try {
      final workspace = await _state.workspace.preview(
        page: widget.page,
        to: version.after,
      );
      final preview = WorkspaceState(workspace, weekBegins: _state.weekBegins);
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
      await _show(version, preview, marks: marks, elsewhere: elsewhere);
    } on Object catch (error) {
      if (!mounted || read != _reads) return;
      await _show(version, null, refused: '$error');
    }
  }

  Future<void> _show(
    BridgeVersion version,
    WorkspaceState? preview, {
    BridgeVersionMarks? marks,
    Map<String, int> elsewhere = const {},
    String? refused,
  }) async {
    final old = _preview;
    setState(() {
      _preview = preview;
      _loaded = version;
      _marks = marks;
      _elsewhere = elsewhere;
      _refused = refused;
    });
    await _close(old);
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
          irreversible: true,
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
    final shown = _loaded ?? chosen;
    final preview = _preview;
    final refused = _refused;
    final area = _area;
    final row = _row;
    final current = chosen == _versions.firstOrNull;
    final restoreReason = chosen == null
        ? 'There is no version to restore'
        : current
        ? 'This is the current version'
        : chosen == _loaded
        ? 'This version cannot be shown'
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
                  shown == null
                      ? 'No versions yet'
                      : shown == _versions.firstOrNull
                      ? 'The current version · read-only'
                      : [
                          'Version from ${whenOf(shown.at.toInt())} · read-only',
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
                onPressed:
                    chosen == null ||
                        current ||
                        preview == null ||
                        chosen != _loaded
                    ? null
                    : () => unawaited(_restore(chosen)),
                disabledReason: restoreReason,
              ),
            ],
          ),
        ),
        Expanded(
          child: refused != null
              ? Align(
                  alignment: .topLeft,
                  child: Padding(
                    padding: const .all(WsMetrics.space5),
                    child: WarningNotice(
                      'Liquid could not show this version: $refused',
                      danger: true,
                    ),
                  ),
                )
              : preview == null || area == null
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

  Widget _list(BuildContext context) {
    final ws = context.ws;
    final read = _read;
    final versions = _versions;
    return ListView.builder(
      key: const Key('page versions'),
      padding: const .all(WsMetrics.space3),
      itemCount: 1 + versions.length + (read?.more ?? false ? 1 : 0),
      itemBuilder: (context, index) {
        if (index == 0) {
          return Padding(
            padding: const .fromLTRB(
              WsMetrics.space2,
              0,
              WsMetrics.space2,
              WsMetrics.space2,
            ),
            child: Text('Versions of $_title', style: smallStyle(ws.textFaint)),
          );
        }
        if (index > versions.length) {
          unawaited(_readOn(read!));
          return const SizedBox.shrink();
        }
        final version = versions[index - 1];
        return InkButton(
          selected: version == _chosen,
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
                Text(whenOf(version.at.toInt())),
                AddressedText(
                  version.savePoint
                      ? 'Save point'
                      : actorName(_state, version.actor, widget.agents),
                  style: smallStyle(ws.textFaint),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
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
