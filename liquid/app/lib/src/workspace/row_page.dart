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

class RowPage extends StatefulWidget {
  const RowPage({
    super.key,
    required this.state,
    required this.open,
    this.version = false,
    this.marks,
    this.shownElsewhere = const {},
    this.agents = const [],
    this.conversation,
  });

  final WorkspaceState state;
  final OpenPage open;
  final bool version;
  final BridgeVersionMarks? marks;
  final Map<String, int> shownElsewhere;
  final List<HostAgent> agents;
  final Widget Function(PageViews views, BridgeView view)? conversation;

  @override
  State<RowPage> createState() => _RowPageState();
}

class _RowPageState extends State<RowPage> {
  late final _writer = PageViews(_state, '');
  final _group = Object();
  late final _follows = FollowedSources(
    _state.workspace,
    changed: () => unawaited(_read()),
    failed: _state.readFailed,
  );
  StreamSubscription<BridgeChange>? _followed;
  BridgeDatabase? _database;
  BridgeRow? _row;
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
      BridgeResource(kind: BridgeResourceKind.table, block: _table),
    ).listen((_) => unawaited(_read()), onError: _state.readFailed);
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

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final place = await _state.rowPages.of(_table, _rowId);
      if (place == null) {
        if (mounted) setState(() => _gone = true);
        return;
      }
      final database = (await _state.read(
        query(BridgeQueryKind.database, block: _table),
      )).database;
      final answer = await _state.read(
        query(BridgeQueryKind.rows, block: _table, row: _rowId),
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
      BridgeMutationKind.setCell,
      row: _rowId,
      field: first.id,
      cell: title.isEmpty ? emptyValue : textValue(BridgeCellKind.text, title),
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
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: WsMetrics.space3),
        if (database.fields.length > 1)
          IgnorePointer(
            ignoring: widget.version,
            child: RowFields(
              data: TableData(
                _writer,
                _table,
                database: database,
                numbers: NumberFormat.decimalPattern(
                  intlLocale(locale, NumberFormat.localeExists),
                ),
                days: intlLocale(locale, DateFormat.localeExists),
              ),
              row: row,
              fields: database.fields.skip(1).toList(),
              group: _group,
              onPast: intoText,
            ),
          ),
        const SectionDivider(key: Key('row page rule')),
      ],
    );
  }

  Widget? _start(BuildContext context, PageViews views) {
    if (widget.version) return null;
    return ListenableBuilder(
      listenable: _state.templatesChanged,
      builder: (context, _) {
        final templates = _state.templates.take(_offeredTemplates).toList();
        if (templates.isEmpty) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(top: WsMetrics.space2),
          child: Wrap(
            spacing: WsMetrics.space2,
            runSpacing: WsMetrics.space2,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text('Start from', style: compactStyle(context.ws.textMuted)),
              for (final (_, template) in templates)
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

  @override
  Widget build(BuildContext context) {
    if (_gone) {
      return const Padding(
        padding: EdgeInsets.all(WsMetrics.space7),
        child: Align(
          alignment: Alignment.topCenter,
          child: TablePlaceholder('This row was deleted.'),
        ),
      );
    }
    final (database, row) = (_database, _row);
    final place = _state.rowPages[widget.open.page];
    if (database == null || row == null || place == null) {
      return const SizedBox.shrink();
    }
    final first = database.fields.firstOrNull;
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
        BridgeFieldKind.text => (title) => _rename(first!, title),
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
