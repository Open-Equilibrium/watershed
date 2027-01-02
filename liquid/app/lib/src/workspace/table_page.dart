import 'dart:async';

import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../rust/api/database.dart';
import '../owns.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'import_files.dart';
import 'lookup.dart';
import 'moved_rows.dart' show filesOverwrittenLater, staysBehindText;
import 'page_icon.dart';
import 'page_delete.dart';
import 'page_template.dart';
import 'page_views.dart';
import 'pending_values.dart';
import 'stored_name.dart';
import 'table_block.dart';
import 'table_export_dialog.dart';
import 'roles.dart' show ProtectedMark, protectTable;
import 'table_view_parts.dart';
import 'template_lines.dart';
import 'workspace_state.dart';

class const TablePage({
  super.key,
  required final WorkspaceState state,
  required final String table,
  final String? row,
  final int? rowReveal,
  final BridgeFilter? filter,
}) extends StatefulWidget {
  @override
  State<TablePage> createState() => _TablePageState();
}

typedef _Shown = ({String area, String page, String pageTitle, String title});

class _TablePageState() extends State<TablePage> with Owns {
  late var _views = PageViews(widget.state, '');
  BridgeView? _opened;
  StreamSubscription<BridgeChange>? _parent;
  var _titleHovered = false;
  late final _nameFocus = own(FocusNode(debugLabel: 'Table name'));

  List<_Shown> _shown = const [];
  String? _pageTemplate;
  int _reads = 0;

  BridgeTable? get _table => widget.state.tables.value.byId(widget.table);

  @override
  void initState() {
    super.initState();
    listen(widget.state.tables, _tablesChanged);
    own(
      follow(
        widget.state.workspace,
        BridgeResource(kind: .table, block: widget.table),
      ).listen((_) => unawaited(_readShown())),
    );
  }

  void _tablesChanged() {
    if (!mounted) return;
    unawaited(_readShown());
    setState(() {});
  }

  Future<void> _readShown() async {
    final read = ++_reads;
    try {
      await widget.state.pageWork(widget.table)?.catchError((_) {});
      if (!mounted) return;
      final database = await widget.state.read(
        query(.database, block: widget.table),
      );
      if (!mounted || read != _reads || database.database == null) return;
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
      if (!mounted || read != _reads) return;
      final page = answer.follows.firstOrNull?.page ?? '';
      if (_views.page != page) {
        unawaited(_parent?.cancel());
        _views.dispose();
        _views = PageViews(widget.state, page);
        _parent = page.isEmpty
            ? null
            : follow(widget.state.workspace, answer.follows.single).listen(
                (_) => unawaited(_readShown()),
                onError: widget.state.readFailed,
              );
      }
      setState(() {
        _opened = answer.views.single;
        _shown = shown;
        _pageTemplate = database.database?.pageTemplate;
      });
    } on Object catch (error) {
      if (mounted && read == _reads) widget.state.readFailed(error);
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
      cancelFirst: true,
      title: 'Delete the earlier versions of “$name”?',
      action: 'Delete earlier versions',
      text:
          'The Table stays as it is now. Its earlier versions, and the '
          'rows, their Pages and the values only they still hold, leave '
          'this device for good. History keeps its entries without their content, and none '
          'of them can be reverted afterwards. '
          'Existing dates will no longer start Automations.$stays\n\n'
          '$filesOverwrittenLater',
    );
    if (!confirmed || !mounted) return;
    await widget.state.purge('the earlier versions', table: widget.table);
  }

  @override
  void dispose() {
    unawaited(_parent?.cancel());
    _views.dispose();
    super.dispose();
  }

  String? _template(BridgeTable table) =>
      widget.state.templates.around(table.area, table.template).lastOrNull;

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
                    NameField(
                      field: const Key('table page name'),
                      owner: widget.state,
                      stored: table.name,
                      target: widget.state.pendingValues.editing(
                        draftAt(widget.table, view: 'name'),
                        table,
                      ),
                      restore: () async {
                        final read = await widget.state.read(
                          query(.database, block: widget.table),
                        );
                        return (read.database!.name, read.revision);
                      },
                      rename: (version, name) => widget.state.apply(
                        mutation(
                          .renameDatabase,
                          version: version,
                          block: widget.table,
                          text: name,
                        ),
                      ),
                      focusNode: _nameFocus,
                      style: Theme.of(context).textTheme.displaySmall,
                    ),
                    ListenableBuilder(
                      listenable: _nameFocus,
                      builder: (context, _) =>
                          _nameFocus.hasFocus && _shown.isNotEmpty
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
                        if (_template(table) case final template?)
                          TemplatePartLine(
                            state: widget.state,
                            area: table.area,
                            template: template,
                            open: table.id,
                            what: 'Table',
                          ),
                        ListenableBuilder(
                          listenable: .merge([
                            widget.state.areas,
                            widget.state.pages(table.area),
                            widget.state.rowPages,
                          ]),
                          builder: (context, _) => OneLine(
                            '${widget.state.tablePath(table)} › ${titled(table.name)}',
                            smallStyle(context.ws.textMuted),
                          ),
                        ),
                        const SizedBox(height: WsMetrics.space3),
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
                                  () {
                                    final live = _views
                                        .tableQueries[_opened?.id]
                                        ?.call();
                                    if (live != null) return live.export();
                                    unawaited(
                                      exportTable(
                                        context,
                                        widget.state,
                                        name: titled(table.name),
                                        table: table.id,
                                      ),
                                    );
                                  },
                                ),
                              ],
                              items: [
                                (
                                  LucideIcons.trash,
                                  'Delete earlier versions…',
                                  () => unawaited(_purge()),
                                ),
                                if (table.app == null)
                                  (
                                    LucideIcons.trash,
                                    'Move to Trash',
                                    () => unawaited(
                                      deleteTableAsked(
                                        context,
                                        widget.state,
                                        table,
                                      ),
                                    ),
                                  ),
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
                        if (_opened case final opened?)
                          TableBlock(
                            key: ValueKey((
                              _views.page,
                              opened.id,
                              widget.filter,
                            )),
                            linkedFilter: widget.filter,
                            views: _views,
                            fullPage: true,
                            row: widget.row,
                            rowReveal: widget.rowReveal,
                            view: opened,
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

class const _ShownIn({
  required final List<_Shown> shown,
  required final void Function(_Shown shown) onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      key: const Key('shown in'),
      spacing: WsMetrics.space2,
      children: [
        Text('Shown on', style: smallStyle(ws.textFaint)),
        for (final at in {for (final view in shown) view.page: view}.values)
          InkButton(
            onTap: () => onOpen(at),
            child: OneLine(titled(at.pageTitle), smallStyle(ws.text)),
          ),
      ],
    );
  }
}
