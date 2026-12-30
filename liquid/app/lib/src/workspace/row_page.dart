import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/history.dart' show BridgeVersionMarks;
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_review.dart';
import 'automations.dart' show tableName;
import 'block_insert.dart';
import 'cell_values.dart';
import 'follow.dart';
import 'lookup.dart';
import 'page_view.dart';
import 'page_views.dart';
import 'row_fields.dart';
import 'section_block.dart' show SectionDivider;
import 'table_cells.dart';
import 'table_data.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

const _offeredTemplates = 3;

class const RowPage({
  super.key,
  required final WorkspaceState state,
  required final OpenPage open,
  final bool version = false,
  final BridgeVersionMarks? marks,
  final Map<String, int> shownElsewhere = const {},
  final List<HostAgent> agents = const [],
  final Widget Function(PageViews views, BridgeView view)? conversation,
}) extends StatefulWidget {
  @override
  State<RowPage> createState() => _RowPageState();
}

class _RowPageState() extends State<RowPage> {
  late final _writer = PageViews(_state, '');
  final _group = Object();
  late final _follows = FollowedSources(
    _state,
    changed: () => unawaited(_read()),
    failed: _state.readFailed,
  );
  StreamSubscription<BridgeChange>? _followed;
  BridgeDatabase? _database;
  BridgeRow? _row;
  BridgeRowPage? _earlier;
  var _gone = false;
  int _reads = 0;

  WorkspaceState get _state => widget.state;
  String get _table => widget.open.rowOf!;
  String get _rowId => widget.open.row!;

  @override
  void initState() {
    super.initState();
    _state.rowPages.addListener(_changed);
    _followed = follow(
      _state.workspace,
      BridgeResource(kind: .table, block: _table),
    ).listen((_) => unawaited(_read()), onError: _state.readFailed);
    if (!widget.version) unawaited(_readEarlier());
  }

  @override
  void dispose() {
    _state.rowPages.removeListener(_changed);
    unawaited(_followed?.cancel());
    _follows.dispose();
    _writer.dispose();
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  Future<void> _readEarlier() async {
    try {
      final answer = await _state.read(query(.rowPage, page: widget.open.page));
      if (mounted) setState(() => _earlier = answer.earlierPage);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final place = await _state.rowPages.of(_table, _rowId);
      if (place == null) {
        if (mounted) setState(() => _gone = true);
        return;
      }
      final database = (await _state.read(query(.database, block: _table)))
          .database;
      final answer = await _state.read(
        query(.rows, block: _table, row: _rowId),
      );
      if (!mounted || read != _reads) return;
      _follows.sync(answer.follows);
      setState(() {
        _database = database;
        _row = answer.rows.firstOrNull;
        _gone = _row == null;
      });
    } on Object catch (error) {
      if (mounted && read == _reads) _state.readFailed(error);
    }
  }

  Future<void> _rename(BridgeField first, String title) => _writer.write(
    TableWriter(_writer, _table).change(
      .setCell,
      row: _rowId,
      field: first.id,
      cell: title.isEmpty ? emptyValue : textValue(.text, title),
    ),
    const [],
  );

  Widget _fields(
    BuildContext context,
    BridgeDatabase database,
    BridgeRow row,
    VoidCallback intoText,
  ) {
    final locale = Localizations.localeOf(context);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        const SizedBox(height: WsMetrics.space3),
        if (database.fields.besideTitle.isNotEmpty)
          IgnorePointer(
            ignoring: widget.version,
            child: RowFields(
              data: TableData(
                _writer,
                _table,
                database: database,
                numbers: .decimalPattern(
                  intlLocale(locale, NumberFormat.localeExists),
                ),
                days: intlLocale(locale, DateFormat.localeExists),
              ),
              row: row,
              fields: database.fields.besideTitle,
              group: _group,
              onPast: intoText,
            ),
          ),
        if (_earlier case final earlier?)
          Align(
            alignment: .centerStart,
            child: GhostButton(
              key: const Key('earlier page'),
              icon: LucideIcons.history,
              label:
                  'Earlier comments and versions in '
                  '${titled(_state.areas.value.byId(earlier.area)?.name)}',
              onPressed: () => _state.openRowPage(earlier),
            ),
          ),
        const SectionDivider(key: Key('row page rule')),
      ],
    );
  }

  Widget? _start(BuildContext context, PageViews views) {
    if (widget.version) return null;
    return ListenableBuilder(
      listenable: _state.templates.changed,
      builder: (context, _) {
        final named = _database?.pageTemplate;
        final usable = _state.templates.usableIn(
          _state.tables.value.byId(_table)?.template,
        );
        final templates = [
          ...usable.where((template) => template.id == named),
          ...usable.where((template) => template.id != named),
        ].take(_offeredTemplates);
        if (templates.isEmpty) return const SizedBox.shrink();
        return Padding(
          padding: const .only(top: WsMetrics.space2),
          child: Wrap(
            spacing: WsMetrics.space2,
            runSpacing: WsMetrics.space2,
            crossAxisAlignment: .center,
            children: [
              Text('Start from', style: compactStyle(context.ws.textMuted)),
              for (final template in templates)
                SecondaryButton(
                  key: ValueKey('start from ${template.id}'),
                  icon: LucideIcons.file,
                  label: titled(template.title),
                  onPressed: () =>
                      views.insertTemplate(template.id, null).ignore(),
                ),
            ],
          ),
        );
      },
    );
  }

  Widget _closed(BridgeRowPage place, String table) => WorkspacePage(
    key: ValueKey('closed ${place.page}'),
    state: _state,
    open: widget.open,
    version: true,
    closed: true,
    agents: widget.agents,
    conversation: widget.conversation,
    header: Padding(
      padding: const .symmetric(horizontal: WsMetrics.space7),
      child: WarningNotice(
        'This row moved to ${tableName(_state, table)}. Its text, comments '
        'and versions until then stay readable here.',
        info: true,
        actions: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              GhostButton(
                label: 'Open the row',
                focusable: true,
                onPressed: () =>
                    unawaited(_state.openRow(place.table, place.row)),
              ),
              GhostButton(
                label: 'Page history',
                focusable: true,
                onPressed: () => _state.pageHistory.value = place.page,
              ),
            ],
          ),
        ],
      ),
    ),
    row: (
      written: true,
      titled: (_, title) => title,
      fields: (_, _) => const SectionDivider(key: Key('row page rule')),
      start: (_, _) => null,
    ),
  );

  @override
  Widget build(BuildContext context) {
    if (_state.rowPages[widget.open.page] case final place?
        when !widget.version) {
      if (place.movedTo case final table?) return _closed(place, table);
    }
    if (_gone) {
      return const Padding(
        padding: .all(WsMetrics.space7),
        child: Align(
          alignment: .topCenter,
          child: TablePlaceholder('This row was deleted.'),
        ),
      );
    }
    final (database, row) = (_database, _row);
    final place = _state.rowPages[widget.open.page];
    if (database == null || row == null || place == null) {
      return const SizedBox.shrink();
    }
    final first = database.fields.title;
    return WorkspacePage(
      key: ValueKey(widget.open.page),
      state: _state,
      open: widget.open,
      version: widget.version,
      marks: widget.marks,
      shownElsewhere: widget.shownElsewhere,
      agents: widget.agents,
      conversation: widget.conversation,
      rename: switch (first?.kind) {
        .text => (title) => _rename(first!, title),
        _ => null,
      },
      row: (
        written: place.written,
        titled: (context, title) => first == null
            ? title
            : reviewedCell(
                context,
                _table,
                _rowId,
                first.id,
                title,
                kind: first.kind,
                value: null,
                fills: true,
              ),
        fields: (context, intoText) =>
            _fields(context, database, row, intoText),
        start: _start,
      ),
    );
  }
}
