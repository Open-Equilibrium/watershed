import 'table_cells.dart';

import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/history.dart' show BridgeObjectChange;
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
import 'table_data.dart';
import 'table_view_parts.dart';
import 'unsaved_value.dart';
import 'workspace_state.dart';
import '../owns.dart';

const _offeredTemplates = 3;

class const RowPage({
  super.key,
  required final WorkspaceState state,
  required final OpenPage open,
  final bool version = false,
  final List<BridgeObjectChange> marks = const [],
  final List<HostAgent> agents = const [],
  final Widget Function(PageViews views, BridgeView view)? conversation,
}) extends StatefulWidget {
  @override
  State<RowPage> createState() => _RowPageState();
}

class _RowPageState() extends State<RowPage> with Owns {
  late final _writer = own(PageViews(_state, ''));
  final _group = Object();
  late final _follows = own(
    FollowedSources(
      _state,
      changed: () => unawaited(_read()),
      failed: _state.readFailed,
    ),
  );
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
    listen(_state.rowPages, _changed);
    own(
      follow(
        _state.workspace,
        BridgeResource(kind: .table, block: _table),
      ).listen((_) => unawaited(_read()), onError: _state.readFailed),
    );
    if (!widget.version) unawaited(_readEarlier());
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

  Future<void> _rename(BridgeField first, String before, String title) =>
      TableWriter(_writer, _table).setCell(
        _rowId,
        first.id,
        title.isEmpty ? emptyValue : textValue(.text, title),
        from: before.isEmpty ? emptyValue : textValue(.text, before),
      );

  String? _unread(BridgeRow row, BridgeField first) =>
      switch (_state.pendingValues.unread(_table, row, first.id)) {
        final value? => value.cell?.text ?? '',
        null => null,
      };

  bool _discard(BridgeField first) {
    final pending = _state.pendingValues;
    if (pending.refusal(_table, _rowId, first.id) == null) return false;
    pending.discard((table: _table, row: _rowId), first.id);
    return true;
  }

  Widget _fields(
    BuildContext context,
    BridgeDatabase database,
    BridgeRow row,
    VoidCallback intoText,
  ) {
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
                numbers: .decimalPattern(numbersLocale(context)),
                days: daysLocale(context),
              ),
              row: row,
              fields: database.fields.besideTitle,
              group: _group,
              onPast: intoText,
              marks: {
                for (final mark in widget.marks)
                  if (mark.place.row == row.id) ?mark.place.field: mark,
              },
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
    header: (_) => Padding(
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
                onPressed: () => _state.showHistory(place.page),
              ),
            ],
          ),
        ],
      ),
    ),
    row: (
      rename: null,
      written: true,
      title: null,
      titled: (_, title) => title,
      unread: () => null,
      discard: () => false,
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
      agents: widget.agents,
      conversation: widget.conversation,
      row: (
        rename: switch (first?.kind) {
          .text => (before, title) => _rename(first!, before, title),
          _ => null,
        },
        written: place.written,
        title: first?.id,
        titled: (context, title) => first == null
            ? title
            : ListenableBuilder(
                listenable: _state.pendingValues,
                builder: (context, _) => unsavedMarked(
                  _state,
                  _table,
                  _rowId,
                  first.id,
                  reviewedCell(
                    context,
                    _table,
                    _rowId,
                    first.id,
                    title,
                    kind: first.kind,
                    value: null,
                    fills: true,
                  ),
                ),
              ),
        unread: () => first == null ? null : _unread(row, first),
        discard: () => first != null && _discard(first),
        fields: (context, intoText) =>
            _fields(context, database, row, intoText),
        start: _start,
      ),
    );
  }
}
