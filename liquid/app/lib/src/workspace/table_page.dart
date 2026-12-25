import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'confirm_danger.dart';
import 'explorer.dart' show untitled;
import 'follow.dart';
import 'import_files.dart';
import 'lookup.dart';
import 'moved_rows.dart' show staysBehindText;
import 'page_icon.dart';
import 'page_template.dart';
import 'page_views.dart';
import 'stored_name.dart';
import 'table_block.dart';
import 'table_export_dialog.dart';
import 'table_tabs.dart';
import 'roles.dart' show ProtectedMark, protectTable;
import 'table_view_parts.dart';
import 'workspace_state.dart';

class const TablePage({
  super.key,
  required final WorkspaceState state,
  required final String table,
  final String? row,
  final int? rowReveal,
}) extends StatefulWidget {
  @override
  State<TablePage> createState() => _TablePageState();
}

typedef _Shown = ({String area, String page, String pageTitle, String title});

class _TablePageState() extends State<TablePage> with NamedState<TablePage> {
  late final _views = PageViews(widget.state, '');
  var _titleHovered = false;
  @override
  WorkspaceState get nameOwner => widget.state;

  @override
  String get nameLabel => 'Table name';

  @override
  String get storedName => _table?.name ?? '';

  @override
  Future<void> rename(String name) => widget.state.apply(
    mutation(.renameDatabase, block: widget.table, text: name),
  );

  final _nameHint = ValueNotifier(false);

  List<_Shown> _shown = const [];
  String? _pageTemplate;
  StreamSubscription<BridgeChange>? _followed;
  int _reads = 0;

  BridgeTable? get _table => widget.state.tables.value.byId(widget.table);

  @override
  void initState() {
    super.initState();
    widget.state.tables.addListener(_tablesChanged);
    nameFocus.addListener(() => _nameHint.value = nameFocus.hasFocus);
    _followed = follow(
      widget.state.workspace,
      BridgeResource(kind: .table, block: widget.table),
    ).listen((_) => unawaited(_readShown()));
  }

  void _tablesChanged() {
    if (!mounted) return;
    showName();
    setState(() {});
  }

  Future<void> _readShown() async {
    final read = ++_reads;
    try {
      await widget.state.pageWork(widget.table)?.catchError((_) {});
      if (!mounted) return;
      final answer = await widget.state.read(
        query(.tableViews, block: widget.table),
      );
      final shown = <_Shown>[];
      for (final at in answer.shown) {
        final (area, title) = await _pageOf(at.page);
        if (area == null) continue;
        shown.add((
          area: area,
          page: at.page,
          pageTitle: title,
          title: at.title,
        ));
      }
      final database = await widget.state.read(
        query(.database, block: widget.table),
      );
      if (!mounted || read != _reads) return;
      setState(() {
        _shown = shown;
        _pageTemplate = database.database?.pageTemplate;
      });
    } on Object catch (error) {
      if (mounted) widget.state.readFailed(error);
    }
  }

  Future<(String?, String)> _pageOf(String page) async {
    for (final area in widget.state.areas.value) {
      final found = widget.state.pages(area.id).value.byId(page);
      if (found != null) return (area.id, found.title);
    }
    final row = await widget.state.rowPages.find(page);
    return (row?.area, row?.title ?? '');
  }

  Future<void> _purge() async {
    final name = titled(_table?.name ?? '');
    final String stays;
    try {
      stays = await staysBehindText(widget.state, widget.table);
    } on Object catch (error) {
      widget.state.readFailed(error);
      return;
    }
    if (!mounted) return;
    final confirmed = await confirmDanger(
      context,
      title: 'Delete the earlier versions of “$name”?',
      action: 'Delete earlier versions',
      text:
          'The Table stays as it is now. Its earlier versions, and the '
          'rows, their Pages and the values only they still hold, leave '
          'this device for good. History keeps its entries without their content, and none '
          'of them can be reverted afterwards.$stays',
    );
    if (!confirmed || !mounted) return;
    await widget.state.purge('the earlier versions', table: widget.table);
  }

  Future<({int rows, int pages, List<BridgeDependent> dependents})>
  _counts() async {
    final dependents = await widget.state.read(
      query(.tableDependents, block: widget.table),
    );
    return (
      rows: (await widget.state.read(
        query(.rows, block: widget.table, limit: 0),
      )).count,
      pages: dependents.count,
      dependents: dependents.dependents,
    );
  }

  String _going(int rows, int pages) => switch (pages) {
    0 => 'Its ${rowCount(rows)} go with it',
    _ => 'Its ${rowCount(rows)} go with it, $pages of them with a Page',
  };

  Future<void> _delete() async {
    final title = 'Delete the Table “${titled(_table?.name ?? '')}”?';
    final pages = {for (final shown in _shown) titled(shown.pageTitle)};
    final views = _shown.length;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => LoadedDialog(
        onError: widget.state.readFailed,
        title: title,
        load: _counts(),
        builder: (_, counts) => DangerDialog(
          title: title,
          action: 'Delete Table',
          children: [
            Text(
              views == 0
                  ? '${_going(counts.rows, counts.pages)}.'
                  : '${_going(counts.rows, counts.pages)}, and so do its '
                        '$views ${views == 1 ? 'View' : 'Views'} on '
                        '${_list(pages.toList())}.',
              style: DangerDialog.text(context),
            ),
            if (counts.dependents.isNotEmpty) DependentsList(counts.dependents),
          ],
        ),
      ),
    );
    if (confirmed != true || !mounted) return;
    await widget.state.deleteTable(widget.table);
  }

  @override
  void dispose() {
    widget.state.tables.removeListener(_tablesChanged);
    unawaited(_followed?.cancel());
    _nameHint.dispose();
    _views.dispose();
    super.dispose();
  }

  Widget _titleBlock(BridgeTable table) {
    final ws = context.ws;
    return MouseRegion(
      onEnter: (_) => setState(() => _titleHovered = true),
      onExit: (_) => setState(() => _titleHovered = false),
      child: Column(
        crossAxisAlignment: .start,
        children: [
          if (table.icon.isEmpty)
            TitleIconButton(
              state: widget.state,
              icon: '',
              shown: _titleHovered || table.name.isEmpty,
              onIcon: (icon) => widget.state.setTableIcon(widget.table, icon),
            ),
          Row(
            crossAxisAlignment: .start,
            children: [
              if (table.icon.isNotEmpty)
                Padding(
                  padding: const .only(right: WsMetrics.space2),
                  child: TitleIconButton(
                    state: widget.state,
                    icon: table.icon,
                    shown: true,
                    size: WsMetrics.fsTitle,
                    onIcon: (icon) =>
                        widget.state.setTableIcon(widget.table, icon),
                  ),
                ),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    TextField(
                      key: const Key('table page name'),
                      controller: name.controller,
                      focusNode: nameFocus,
                      style: Theme.of(context).textTheme.displaySmall,
                      decoration: .collapsed(
                        hintText: untitled,
                        hintStyle: TextStyle(color: ws.textFaint),
                      ),
                    ),
                    ValueListenableBuilder(
                      valueListenable: _nameHint,
                      builder: (context, shown, _) => shown && _shown.isNotEmpty
                          ? Padding(
                              padding: const .only(top: WsMetrics.space2),
                              child: Text(
                                _shown.length == 1
                                    ? 'Renames the Table in its View'
                                    : 'Renames the Table in all ${_shown.length} Views',
                                style: smallStyle(ws.textMuted),
                              ),
                            )
                          : const SizedBox.shrink(),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final table = _table;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        ValueListenableBuilder(
          valueListenable: widget.state.problem,
          builder: (context, problem, _) => problem == null
              ? const SizedBox.shrink()
              : Padding(
                  padding: const .symmetric(horizontal: WsMetrics.space7),
                  child: WarningNotice(problem, danger: true),
                ),
        ),
        Expanded(
          child: RowsDrop(
            state: widget.state,
            table: table,
            child: SingleChildScrollView(
              padding: const .fromLTRB(
                WsMetrics.space7,
                28,
                WsMetrics.space7,
                WsMetrics.space8,
              ),
              child: table == null
                  ? const TablePlaceholder('This Table was deleted.')
                  : Column(
                      crossAxisAlignment: .stretch,
                      children: [
                        Row(
                          crossAxisAlignment: .start,
                          children: [
                            Expanded(child: _titleBlock(table)),
                            if (table.protected)
                              const Padding(
                                padding: .only(
                                  top: WsMetrics.space3,
                                  right: WsMetrics.space3,
                                ),
                                child: ProtectedMark(),
                              ),
                            MoreMenu(
                              key: const Key('table actions'),
                              setting: () => pageTemplateSetting(
                                context,
                                widget.state,
                                widget.table,
                                template: _pageTemplate,
                              ),
                              plain: [
                                if (table.protected)
                                  (
                                    LucideIcons.lockOpen,
                                    'Stop protecting',
                                    () => widget.state
                                        .apply(
                                          mutation(
                                            .unprotectTable,
                                            block: widget.table,
                                          ),
                                        )
                                        .ignore(),
                                  )
                                else
                                  (
                                    LucideIcons.lock,
                                    'Protect…',
                                    () => unawaited(
                                      protectTable(
                                        context,
                                        widget.state,
                                        widget.table,
                                        table.name,
                                      ),
                                    ),
                                  ),
                              ],
                              items: [
                                (
                                  LucideIcons.upload,
                                  'Import rows…',
                                  () => unawaited(
                                    pickRows(context, widget.state, table),
                                  ),
                                ),
                                (
                                  LucideIcons.download,
                                  'Export…',
                                  () => unawaited(
                                    exportTable(
                                      context,
                                      widget.state,
                                      name: titled(table.name),
                                      table: table.id,
                                    ),
                                  ),
                                ),
                                (
                                  LucideIcons.trash,
                                  'Delete earlier versions…',
                                  () => unawaited(_purge()),
                                ),
                                (LucideIcons.trash, 'Delete Table…', _delete),
                              ],
                            ),
                          ],
                        ),
                        const SizedBox(height: WsMetrics.space4),
                        if (_shown.isNotEmpty) ...[
                          _ShownIn(
                            shown: _shown,
                            onOpen: (shown) => unawaited(
                              widget.state.openPageById(shown.page),
                            ),
                          ),
                          const SizedBox(height: WsMetrics.space4),
                        ],
                        TableBlock(
                          views: _views,
                          fullPage: true,
                          row: widget.row,
                          rowReveal: widget.rowReveal,
                          view: BridgeView(
                            id: 'table ${widget.table}',
                            block: widget.table,
                            title: table.name,
                            kind: .database,
                            tabs: [tabOfLayout(.table)],
                          ),
                        ),
                      ],
                    ),
            ),
          ),
        ),
      ],
    );
  }
}

String _list(List<String> names) => switch (names) {
  [] => '',
  [final one] => one,
  [...final rest, final last] => '${rest.join(', ')} and $last',
};

class const _ShownIn({
  required final List<_Shown> shown,
  required final void Function(_Shown shown) onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      key: const Key('shown in'),
      padding: const .all(WsMetrics.space2),
      decoration: roundedBox(ws.subtle),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const .symmetric(
              horizontal: WsMetrics.space2,
              vertical: WsMetrics.space1,
            ),
            child: Text('Shown in', style: smallStyle(ws.textFaint)),
          ),
          for (final at in shown)
            InkWell(
              borderRadius: .circular(WsMetrics.radius),
              onTap: () => onOpen(at),
              child: Container(
                height: 32,
                padding: const .symmetric(horizontal: WsMetrics.space2),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        titled(at.title),
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: compactStyle(ws.text),
                      ),
                    ),
                    const SizedBox(width: WsMetrics.space3),
                    Flexible(
                      child: Text(
                        titled(at.pageTitle),
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: smallStyle(ws.textFaint),
                      ),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}
