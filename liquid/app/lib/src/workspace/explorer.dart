import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../agent/session_menus.dart';
import '../agent/side_row.dart';
import '../controls.dart';
import '../format.dart' show plural;
import '../menu.dart';
import '../rust/api/history.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../rust/api/source.dart';
import '../session/session_state.dart';
import 'agent_review.dart' show ReviewCount;
import 'open_aside.dart';
import 'page_delete.dart';
import 'page_icon.dart';
import 'repository_add_dialog.dart';
import 'repository_source_actions.dart';
import 'source_kind.dart'
    show sourceDeletedForGood, sourceIcon, sourceListIcon, sourceListName;
import 'workspace_general.dart';
import 'workspace_state.dart';

part 'source_row.dart';

const untitled = 'Untitled';

class const Explorer({
  super.key,
  required final WorkspaceState state,
  final bool underRow = false,
  final SessionState? sessions,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.areas,
    builder: (context, areas, _) => SliverMainAxisGroup(
      slivers: [
        for (final (index, area) in areas.indexed)
          _Area(
            key: ValueKey(area.id),
            state: state,
            sessions: sessions,
            area: area,
            underRow: underRow && index == 0,
          ),
        _Tables(state: state, underRow: underRow && areas.isEmpty),
        _Templates(state: state),
      ],
    ),
  );
}

class const SidebarHeading(
  final String text, {
  super.key,
  final Widget? trailing,
  final bool? folded,
  final VoidCallback? onToggle,
  final bool underRow = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final folded = this.folded;
    final label = Row(
      mainAxisSize: .min,
      children: [
        Flexible(
          child: Text(
            text,
            maxLines: 1,
            overflow: .ellipsis,
            style: TextStyle(
              color: ws.textMuted,
              fontSize: WsMetrics.fsSmall,
              height: WsMetrics.lhSmall / WsMetrics.fsSmall,
              fontWeight: WsMetrics.fwSemibold,
            ),
          ),
        ),
        if (folded != null) ...[
          const SizedBox(width: WsMetrics.space1),
          Icon(
            folded ? LucideIcons.chevronRight : LucideIcons.chevronDown,
            size: 11,
            color: ws.textMuted,
          ),
        ],
      ],
    );
    return Padding(
      padding: .fromSTEB(sideInset, underRow ? 10 : 14, 3, 4),
      child: SizedBox(
        height: WsMetrics.lhSmall,
        child: Row(
          children: [
            Expanded(
              child: Align(
                alignment: .centerStart,
                child: onToggle == null
                    ? label
                    : Semantics(
                        button: true,
                        label: '${folded! ? 'Unfold' : 'Fold'} $text',
                        child: GestureDetector(
                          key: Key('fold $text'),
                          behavior: .opaque,
                          onTap: onToggle,
                          child: ExcludeSemantics(child: label),
                        ),
                      ),
              ),
            ),
            if (trailing case final trailing?)
              SizedBox(
                width: 24,
                child: OverflowBox(maxHeight: 24, child: trailing),
              ),
          ],
        ),
      ),
    );
  }
}

class const _Tables({
  required final WorkspaceState state,
  final bool underRow = false,
}) extends StatefulWidget {
  @override
  State<_Tables> createState() => _TablesState();
}

class _TablesState() extends State<_Tables> {
  static const _section = 'tables';
  bool _hovered = false;

  void _newTable() {
    final state = widget.state;
    final area =
        state.open.value?.area.nonEmpty ?? state.areas.value.firstOrNull?.id;
    if (area == null) return;
    unawaited(state.newTable(area).catchError((_) {}));
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    return ListenableBuilder(
      listenable: .merge([state.tables, state.folded, state.open]),
      builder: (context, _) {
        final folded = state.folded.value.contains(_section);
        final open = state.open.value?.table ?? state.open.value?.rowOf;
        final tables = state.tables.value;
        return SliverMainAxisGroup(
          slivers: [
            SliverToBoxAdapter(
              child: MouseRegion(
                onEnter: (_) => setState(() => _hovered = true),
                onExit: (_) => setState(() => _hovered = false),
                child: SidebarHeading(
                  'Tables',
                  underRow: widget.underRow,
                  folded: folded,
                  onToggle: () => state.toggleFold(_section),
                  trailing: HeadingButton(
                    tooltip: 'New Table',
                    shown: _hovered,
                    onPressed: _newTable,
                  ),
                ),
              ),
            ),
            if (!folded)
              SliverList.builder(
                itemCount: tables.length,
                itemBuilder: (context, index) {
                  final table = tables[index];
                  return _TableRow(
                    key: ValueKey(table.id),
                    table: table,
                    selected: table.id == open,
                    reviews: state.reviews,
                    onOpen: () => state.openTable(table.id),
                  );
                },
              ),
          ],
        );
      },
    );
  }
}

class const _Templates({required final WorkspaceState state})
    extends StatelessWidget {
  static const _section = 'templates';

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.templatesChanged, state.folded, state.open]),
    builder: (context, _) {
      final templates = state.templates;
      if (templates.isEmpty) {
        return const SliverToBoxAdapter(child: SizedBox.shrink());
      }
      final folded = state.folded.value.contains(_section);
      return SliverMainAxisGroup(
        slivers: [
          SliverToBoxAdapter(
            child: SidebarHeading(
              'Templates',
              folded: folded,
              onToggle: () => state.toggleFold(_section),
            ),
          ),
          if (!folded)
            SliverList.builder(
              itemCount: templates.length,
              itemBuilder: (context, index) {
                final (area, template) = templates[index];
                void open() => state.open.value = OpenPage(area, template.id);
                return RowMenu(
                  key: ValueKey('template ${template.id}'),
                  actions: [
                    openInNewTab(context, open),
                    null,
                    RowAction(
                      'New Page from template',
                      () => unawaited(state.newPageFrom(area, template.id)),
                    ),
                    RowAction(
                      'Duplicate',
                      () => unawaited(
                        state.duplicatePage(template.id, template: true),
                      ),
                    ),
                  ],
                  builder: (context, menu, _) => _RowShell(
                    selected: state.open.value?.page == template.id,
                    onOpen: open,
                    children: [
                      const SizedBox(width: 12 + WsMetrics.space2),
                      SizedBox(
                        width: 18,
                        child: Center(
                          child: PageIcon(
                            template.icon,
                            fallback: LucideIcons.filePlus,
                          ),
                        ),
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(
                        child: Text(
                          template.title.isEmpty ? untitled : template.title,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: _rowText(
                            context,
                            selected: state.open.value?.page == template.id,
                          ),
                        ),
                      ),
                      menu,
                    ],
                  ),
                );
              },
            ),
        ],
      );
    },
  );
}

extension on String {
  String? get nonEmpty => isEmpty ? null : this;
}

class const _RowShell({
  required final bool selected,
  required final VoidCallback? onOpen,
  final int depth = 0,
  required final List<Widget> children,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final row = Container(
      height: WsMetrics.rowSide,
      padding: EdgeInsetsDirectional.only(
        start: sideInset + depth * 18,
        end: sideInset,
      ),
      child: Row(children: children),
    );
    final onOpen = this.onOpen;
    if (onOpen == null) return row;
    return Semantics(
      selected: selected,
      child: OpensRow(
        onOpen: onOpen,
        builder: (context, onTap) => InkWell(
          onTap: onTap,
          customBorder: sideRowShape,
          child: selected ? SoftStart(child: row) : row,
        ),
      ),
    );
  }
}

TextStyle _rowText(BuildContext context, {required bool selected}) {
  final ws = context.ws;
  return TextStyle(
    color: selected ? ws.text : ws.textMuted,
    fontSize: WsMetrics.fsSide,
    height: WsMetrics.lhSide / WsMetrics.fsSide,
    fontWeight: selected ? WsMetrics.fwSemibold : null,
  );
}

class const _TableRow({
  super.key,
  required final BridgeTable table,
  required final bool selected,
  required final ValueListenable<List<BridgePending>> reviews,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _RowShell(
      selected: selected,
      onOpen: onOpen,
      children: [
        const SizedBox(width: 12 + WsMetrics.space2),
        SizedBox(
          width: 18,
          child: Center(
            child: PageIcon(table.icon, fallback: LucideIcons.table),
          ),
        ),
        const SizedBox(width: WsMetrics.space3),
        Expanded(
          child: Text(
            table.name.isEmpty ? untitled : table.name,
            maxLines: 1,
            overflow: .ellipsis,
            style: _rowText(context, selected: selected),
          ),
        ),
        _ToReview(
          of: table.id,
          reviews: reviews,
          counts: (item) => item.tables.contains(table.id),
        ),
      ],
    );
  }
}

class const _ToReview({
  required final String of,
  required final ValueListenable<List<BridgePending>> reviews,
  required final bool Function(BridgePending item) counts,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: reviews,
    builder: (context, pending, _) {
      final count = pending.where(counts).length;
      if (count == 0) return const SizedBox.shrink();
      return ReviewCount(
        key: ValueKey('review count $of'),
        count: count,
        label: '${plural(count, 'agent change')} to review',
      );
    },
  );
}

class const _Area({
  super.key,
  required final WorkspaceState state,
  required final BridgeArea area,
  final SessionState? sessions,
  final bool underRow = false,
}) extends StatefulWidget {
  @override
  State<_Area> createState() => _AreaState();
}

class _AreaState() extends State<_Area> {
  final _expanded = <String>{};
  final _folders = <String, List<BridgeFileEntry>>{};
  final _watches = <String, StreamSubscription<void>>{};
  final _settles = <String, Timer>{};

  String _key(String source, String inside) => 'source:$source:$inside';

  Future<void> _read(String source, String inside) async {
    try {
      final folder = await widget.state.workspace.sourceFolder(
        sourceId: source,
        inside: inside,
      );
      _folders[_key(source, inside)] = folder.entries;
    } on Object catch (error) {
      widget.state.readFailed(error);
    }
  }

  Future<void> _unfold(String source, String inside) async {
    final key = _key(source, inside);
    final opening = !_expanded.remove(key);
    if (opening) _expanded.add(key);
    _follow(source);
    if (opening) await _read(source, inside);
    if (mounted) setState(() {});
  }

  void _follow(String source) {
    final prefix = _key(source, '');
    if (_expanded.any((key) => key.startsWith(prefix))) {
      _watches[source] ??= widget.state.watchSource(source).listen((_) {
        _settles[source]?.cancel();
        _settles[source] = Timer(
          const Duration(milliseconds: 200),
          () => unawaited(_rereadOpen(source)),
        );
      });
      return;
    }
    unawaited(_watches.remove(source)?.cancel());
    _settles.remove(source)?.cancel();
  }

  Future<void> _rereadOpen(String source) async {
    final prefix = _key(source, '');
    for (final key
        in _expanded.where((key) => key.startsWith(prefix)).toList()) {
      await _read(source, key.substring(prefix.length));
    }
    if (mounted) setState(() {});
  }

  void _toggleRepository(String source) {
    if (!_expanded.remove('repository:$source')) {
      _expanded.add('repository:$source');
    }
    setState(() {});
  }

  void _sourceRows(
    List<Widget> rows,
    BridgeSource source,
    String inside,
    int depth,
    OpenPage? opened,
  ) {
    final key = _key(source.id, inside);
    if (source.gone) {
      rows.add(
        RowMenu(
          key: ValueKey(key),
          actions: [
            RowAction(
              'Remove Source',
              () => unawaited(widget.state.removeSource(source.id)),
              danger: true,
            ),
          ],
          builder: (context, menu, shown) => _SourceRow(
            name: sourceDeletedForGood,
            icon: LucideIcons.file,
            depth: depth,
            folder: false,
            expanded: false,
            selected: false,
            onOpen: null,
            onToggle: () {},
            menu: menu,
          ),
        ),
      );
      return;
    }
    if (inside.isEmpty && source.kind == .repository) {
      final unfolded = _expanded.contains('repository:${source.id}');
      rows.add(
        _RepositorySourceRow(
          key: ValueKey('repository:${source.id}'),
          state: widget.state,
          sessions: widget.sessions,
          area: widget.area.id,
          source: source,
          depth: depth,
          expanded: unfolded,
          onToggle: () => _toggleRepository(source.id),
        ),
      );
      if (unfolded) {
        rows.addAll(
          repositoryListRows(
            area: widget.area.id,
            source: source,
            depth: depth + 1,
            opened: opened,
            open: (page) => widget.state.open.value = page,
          ),
        );
      }
      return;
    }
    final folder = inside.isEmpty ? source.kind == .folder : true;
    final name = inside.isEmpty ? source.name : inside.split('/').last;
    rows.add(
      _SourceRow(
        key: ValueKey(key),
        name: name,
        icon: sourceIcon(name, folder: folder),
        depth: depth,
        folder: folder,
        expanded: _expanded.contains(key),
        selected: opened?.source == source.id && opened?.inside == inside,
        onOpen: () => widget.state.open.value = .source(
          widget.area.id,
          source.id,
          inside: inside,
        ),
        onToggle: () => unawaited(_unfold(source.id, inside)),
        drag: inside.isEmpty ? _RowDrag(source.id, source.name) : null,
        onDropped: inside.isEmpty
            ? (dragged) =>
                  _move(dragged, parent: source.parent, after: source.id)
            : null,
      ),
    );
    if (!folder || !_expanded.contains(key)) return;
    for (final entry in _folders[key] ?? const <BridgeFileEntry>[]) {
      final path = inside.isEmpty ? entry.name : '$inside/${entry.name}';
      if (entry.folder) {
        _sourceRows(rows, source, path, depth + 1, opened);
      } else {
        rows.add(
          _SourceRow(
            key: ValueKey(_key(source.id, path)),
            name: entry.name,
            icon: sourceIcon(entry.name, folder: false),
            depth: depth + 1,
            folder: false,
            expanded: false,
            selected: opened?.source == source.id && opened?.inside == path,
            onOpen: () => widget.state.open.value = .source(
              widget.area.id,
              source.id,
              inside: path,
            ),
            onToggle: () {},
          ),
        );
      }
    }
  }

  bool _hovered = false;

  @override
  void initState() {
    super.initState();
    widget.state.open.addListener(_revealOpen);
  }

  @override
  void dispose() {
    widget.state.open.removeListener(_revealOpen);
    for (final watch in _watches.values) {
      unawaited(watch.cancel());
    }
    for (final settle in _settles.values) {
      settle.cancel();
    }
    super.dispose();
  }

  void _revealOpen() {
    final open = widget.state.open.value;
    if (open == null || open.area != widget.area.id) return;
    if (widget.state.folded.value.contains(widget.area.id)) {
      widget.state.toggleFold(widget.area.id);
    }
    final tree = widget.state.pages(widget.area.id).value;
    final parents = {for (final page in tree) page.id: page.parent};
    final added = <String>[];
    for (var at = parents[open.page]; at != null; at = parents[at]) {
      if (_expanded.add(at)) added.add(at);
    }
    if (added.isNotEmpty) setState(() {});
  }

  void _move(_RowDrag dragged, {String? parent, String? after}) {
    if (parent != null) setState(() => _expanded.add(parent));
    unawaited(
      dragged.page
          ? widget.state.movePage(dragged.id, parent: parent, after: after)
          : widget.state.moveSource(dragged.id, parent: parent, after: after),
    );
  }

  void _addSource(String parent) {
    setState(() => _expanded.add(parent));
    unawaited(widget.state.addSource(widget.area.id, parent: parent));
  }

  void _newPage({String? parent}) {
    if (widget.state.folded.value.contains(widget.area.id)) {
      widget.state.toggleFold(widget.area.id);
    }
    if (parent != null) setState(() => _expanded.add(parent));
    unawaited(
      widget.state.newPage(widget.area.id, parent: parent).catchError((_) {}),
    );
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: widget.state.folded,
    builder: (context, folded, _) =>
        _build(context, folded.contains(widget.area.id)),
  );

  Widget _build(BuildContext context, bool folded) {
    return SliverMainAxisGroup(
      slivers: [
        SliverToBoxAdapter(
          child: MouseRegion(
            onEnter: (_) => setState(() => _hovered = true),
            onExit: (_) => setState(() => _hovered = false),
            child: SidebarHeading(
              widget.area.name,
              underRow: widget.underRow,
              folded: folded,
              onToggle: () => widget.state.toggleFold(widget.area.id),
              trailing: MenuButton<VoidCallback>(
                trigger: (open) => HeadingButton(
                  tooltip: 'New Page or Source',
                  shown: _hovered,
                  onPressed: open,
                ),
                onSelected: (run) => run(),
                entries: (choose) => [
                  MenuRow(
                    key: const Key('new page'),
                    icon: LucideIcons.filePlus,
                    label: 'New Page',
                    onTap: () => choose(_newPage),
                  ),
                  for (final (_, template) in widget.state.templates)
                    MenuRow(
                      key: ValueKey('new from ${template.id}'),
                      leading: PageIcon(template.icon),
                      label: template.title.isEmpty ? untitled : template.title,
                      detail: 'Template',
                      onTap: () => choose(
                        () => unawaited(
                          widget.state.newPageFrom(widget.area.id, template.id),
                        ),
                      ),
                    ),
                  const MenuDivider(),
                  MenuRow.submenu(
                    key: const Key('add source'),
                    icon: LucideIcons.folderOpen,
                    label: 'Add Source',
                    submenu: [
                      MenuRow(
                        key: const Key('add file source'),
                        icon: LucideIcons.folder,
                        label: 'File or folder…',
                        onTap: () => choose(
                          () =>
                              unawaited(widget.state.addSource(widget.area.id)),
                        ),
                      ),
                      if (widget.sessions case final sessions?)
                        MenuRow(
                          key: const Key('add repository'),
                          icon: LucideIcons.folderGit,
                          label: 'GitHub repository…',
                          onTap: () => choose(
                            () => unawaited(
                              showRepositoryAddDialog(
                                context,
                                sessions: sessions,
                                workspace: widget.state,
                                area: widget.area.id,
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                  MenuRow(
                    key: const Key('rename area'),
                    icon: LucideIcons.pencil,
                    label: 'Rename area…',
                    onTap: () => choose(
                      () => unawaited(
                        renameArea(context, widget.state, widget.area),
                      ),
                    ),
                  ),
                  MenuRow(
                    key: const Key('import markdown'),
                    icon: LucideIcons.download,
                    label: 'Import Markdown…',
                    onTap: () => choose(
                      () => unawaited(
                        widget.state.importMarkdown(widget.area.id),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        if (!folded)
          ListenableBuilder(
            listenable: .merge([
              widget.state.pages(widget.area.id),
              widget.state.placedSources(widget.area.id),
              widget.state.open,
              widget.state.repositoryLists.stuckSources,
            ]),
            builder: (context, _) {
              final tree = [
                for (final page in widget.state.pages(widget.area.id).value)
                  if (!page.template) page,
              ];
              final opened = widget.state.open.value;
              final open = opened?.page;
              final parents = {for (final page in tree) page.id: page.parent};
              final depths = <String, int>{};
              final rows = <Widget>[];
              final sources = widget.state.placedSources(widget.area.id).value;
              bool shownUnder(String? parent) {
                for (var at = parent; at != null; at = parents[at]) {
                  if (!_expanded.contains(at)) return false;
                }
                return true;
              }

              void sourcesOf(String? parent, int depth) {
                if (!shownUnder(parent)) return;
                for (final source in sources) {
                  if (source.parent == parent) {
                    _sourceRows(rows, source, '', depth, opened);
                  }
                }
              }

              final pending = <String>[];
              for (final (index, page) in tree.indexed) {
                while (pending.isNotEmpty && pending.last != page.parent) {
                  final closed = pending.removeLast();
                  sourcesOf(closed, (depths[closed] ?? 0) + 1);
                }
                pending.add(page.id);
                final depth = depths[page.id] = page.parent == null
                    ? 0
                    : (depths[page.parent] ?? 0) + 1;
                var shown = true;
                for (var at = page.parent; at != null; at = parents[at]) {
                  if (!_expanded.contains(at)) shown = false;
                }
                if (!shown) continue;
                final nests =
                    (index + 1 < tree.length &&
                        tree[index + 1].parent == page.id) ||
                    sources.any((source) => source.parent == page.id);
                rows.add(
                  _PageRow(
                    key: ValueKey(page.id),
                    page: page,
                    depth: depth,
                    nests: nests,
                    expanded: _expanded.contains(page.id),
                    selected: page.id == open,
                    reviews: widget.state.reviews,
                    onOpen: () => widget.state.open.value = OpenPage(
                      widget.area.id,
                      page.id,
                    ),
                    onToggle: () => setState(() {
                      if (!_expanded.remove(page.id)) _expanded.add(page.id);
                    }),
                    onAddInside: () => _newPage(parent: page.id),
                    onDuplicate: ({bool template = false}) => unawaited(
                      widget.state.duplicatePage(page.id, template: template),
                    ),
                    onAddSourceInside: () => _addSource(page.id),
                    onRename: () =>
                        unawaited(renamePage(context, widget.state, page)),
                    accepts: (dragged) =>
                        !dragged.page || !_within(dragged.id, page.id, parents),
                    onAfter: (dragged) =>
                        _move(dragged, parent: page.parent, after: page.id),
                    onDelete: () => unawaited(
                      deletePageAsked(
                        context,
                        widget.state,
                        widget.area.id,
                        page.id,
                      ),
                    ),
                    onDropped: (dragged) => _move(dragged, parent: page.id),
                  ),
                );
              }
              while (pending.isNotEmpty) {
                final closed = pending.removeLast();
                sourcesOf(closed, (depths[closed] ?? 0) + 1);
              }
              sourcesOf(null, 0);
              return SliverList.builder(
                itemCount: rows.length,
                itemBuilder: (context, index) => rows[index],
              );
            },
          ),
      ],
    );
  }
}

class const _PageRow({
  super.key,
  required final BridgePage page,
  required final int depth,
  required final bool nests,
  required final bool expanded,
  required final bool selected,
  required final ValueListenable<List<BridgePending>> reviews,
  required final VoidCallback onOpen,
  required final VoidCallback onToggle,
  required final VoidCallback onAddInside,
  required final void Function({bool template}) onDuplicate,
  required final VoidCallback onAddSourceInside,
  required final VoidCallback onRename,
  required final VoidCallback onDelete,
  required final bool Function(_RowDrag) accepts,
  required final ValueChanged<_RowDrag> onAfter,
  required final ValueChanged<_RowDrag> onDropped,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return RowMenu(
      actions: [
        openInNewTab(context, onOpen),
        null,
        RowAction('Add a Page inside', onAddInside),
        RowAction('Add a Source inside…', onAddSourceInside),
        RowAction('Rename…', onRename),
        RowAction('Duplicate', onDuplicate),
        RowAction('Save as template', () => onDuplicate(template: true)),
        null,
        RowAction('Delete', onDelete, danger: true),
      ],
      builder: (context, menu, shown) => _DropTarget(
        inside: true,
        accepts: accepts,
        onDropped: onDropped,
        child: Draggable<_RowDrag>(
          data: _RowDrag(page.id, page.title, page: true),
          feedback: _DragFeedback(
            name: page.title.isEmpty ? untitled : page.title,
          ),
          childWhenDragging: Opacity(
            opacity: 0.4,
            child: _row(context, menu, shown),
          ),
          child: Stack(
            children: [
              _row(context, menu, shown),
              Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                height: WsMetrics.space2,
                child: _DropTarget(
                  inside: false,
                  accepts: (dragged) => dragged.page && accepts(dragged),
                  onDropped: onAfter,
                  child: const SizedBox.expand(),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _row(BuildContext context, Widget menu, bool shown) {
    final ws = context.ws;
    return Shortcuts(
      shortcuts: activateKeys,
      child: _RowShell(
        selected: selected,
        onOpen: onOpen,
        depth: depth,
        children: [
          SizedBox(
            width: 12,
            child: nests
                ? Semantics(
                    label: expanded ? 'Collapse' : 'Expand',
                    button: true,
                    child: InkWell(
                      key: const Key('disclosure'),
                      onTap: onToggle,
                      borderRadius: .circular(WsMetrics.radius),
                      child: Icon(
                        expanded
                            ? LucideIcons.chevronDown
                            : LucideIcons.chevronRight,
                        size: 11,
                        color: ws.textFaint,
                      ),
                    ),
                  )
                : null,
          ),
          const SizedBox(width: WsMetrics.space2),
          SizedBox(width: 18, child: Center(child: PageIcon(page.icon))),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Text(
              page.title.isEmpty ? untitled : page.title,
              maxLines: 1,
              overflow: .ellipsis,
              style: _rowText(context, selected: selected),
            ),
          ),
          _ToReview(
            of: page.id,
            reviews: reviews,
            counts: (item) => item.pages.contains(page.id),
          ),
          _AddInside(shown: shown, onAdd: onAddInside),
          menu,
        ],
      ),
    );
  }
}

class const _AddInside({
  required final bool shown,
  required final VoidCallback onAdd,
}) extends StatefulWidget {
  @override
  State<_AddInside> createState() => _AddInsideState();
}

class _AddInsideState() extends State<_AddInside> {
  var _focused = false;

  @override
  Widget build(BuildContext context) => Opacity(
    opacity: widget.shown || _focused ? 1 : 0,
    alwaysIncludeSemantics: true,
    child: Tooltip(
      message: 'Add a Page inside',
      child: InkWell(
        borderRadius: .circular(WsMetrics.radius),
        onFocusChange: (focused) => setState(() => _focused = focused),
        onTap: widget.onAdd,
        child: Padding(
          padding: const .all(WsMetrics.space1),
          child: Icon(
            LucideIcons.plus,
            size: WsMetrics.iconSm,
            color: context.ws.textMuted,
          ),
        ),
      ),
    ),
  );
}

class const _RowDrag(
  final String id,
  final String name, {
  final bool page = false,
});

bool _within(String page, String target, Map<String, String?> parents) {
  for (String? at = target; at != null; at = parents[at]) {
    if (at == page) return true;
  }
  return false;
}

class const _DropTarget({
  required final bool inside,
  required final bool Function(_RowDrag) accepts,
  required final ValueChanged<_RowDrag> onDropped,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return DragTarget<_RowDrag>(
      onWillAcceptWithDetails: (details) => accepts(details.data),
      onAcceptWithDetails: (details) => onDropped(details.data),
      builder: (context, candidates, _) => Stack(
        clipBehavior: .none,
        children: [
          child,
          if (candidates.isNotEmpty && inside)
            Positioned.fill(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  border: .all(color: ws.accent),
                  borderRadius: .circular(WsMetrics.radius),
                ),
              ),
            ),
          if (candidates.isNotEmpty && !inside)
            Positioned(
              left: WsMetrics.space3,
              right: WsMetrics.space2,
              bottom: -1,
              child: Container(height: 2, color: ws.accent),
            ),
        ],
      ),
    );
  }
}

class const _DragFeedback({required final String name})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: .transparency,
      child: Opacity(
        opacity: 0.8,
        child: Container(
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space1,
          ),
          decoration: BoxDecoration(
            color: ws.accentSubtle,
            border: .all(color: ws.accent),
            borderRadius: .circular(WsMetrics.radius),
          ),
          child: Text(
            name,
            style: TextStyle(
              color: ws.text,
              fontSize: WsMetrics.fsSide,
              height: WsMetrics.lhSide / WsMetrics.fsSide,
            ),
          ),
        ),
      ),
    );
  }
}
