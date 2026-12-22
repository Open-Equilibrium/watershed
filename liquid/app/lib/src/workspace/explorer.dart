import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../agent/session_menus.dart';
import '../agent/side_row.dart';
import '../controls.dart';
import '../format.dart' show plural;
import '../menu.dart';
import '../rust/api/history.dart';
import '../rust/api/templates.dart';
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
import 'source_kind.dart' show sourceIcon, sourceListIcon, sourceListName;
import 'template_dialog.dart';
import 'template_picker.dart';
import 'workspace_general.dart';
import 'workspace_state.dart';

part 'source_row.dart';

const untitled = 'Untitled';

class Explorer extends StatelessWidget {
  const Explorer({
    super.key,
    required this.state,
    this.underRow = false,
    this.sessions,
  });

  final WorkspaceState state;
  final bool underRow;
  final SessionState? sessions;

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

class SidebarHeading extends StatelessWidget {
  const SidebarHeading(
    this.text, {
    super.key,
    this.trailing,
    this.folded,
    this.onToggle,
    this.underRow = false,
  });

  final String text;
  final Widget? trailing;

  final bool? folded;
  final VoidCallback? onToggle;
  final bool underRow;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final folded = this.folded;
    final label = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(
          child: Text(
            text,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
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
      padding: EdgeInsetsDirectional.fromSTEB(
        sideInset,
        underRow ? 10 : 14,
        3,
        4,
      ),
      child: SizedBox(
        height: WsMetrics.lhSmall,
        child: Row(
          children: [
            Expanded(
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: onToggle == null
                    ? label
                    : Semantics(
                        button: true,
                        label: '${folded! ? 'Unfold' : 'Fold'} $text',
                        child: GestureDetector(
                          key: Key('fold $text'),
                          behavior: HitTestBehavior.opaque,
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

class _Tables extends StatefulWidget {
  const _Tables({required this.state, this.underRow = false});

  final WorkspaceState state;
  final bool underRow;

  @override
  State<_Tables> createState() => _TablesState();
}

class _TablesState extends State<_Tables> {
  static const _section = 'tables';
  bool _hovered = false;

  void _newTable() {
    final state = widget.state;
    final area = state.shownArea;
    if (area == null) return;
    unawaited(state.newTable(area).catchError((_) {}));
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    return ListenableBuilder(
      listenable: Listenable.merge([state.tables, state.folded, state.open]),
      builder: (context, _) {
        final folded = state.folded.value.contains(_section);
        final open = state.open.value?.table;
        final tables = state.templates.offered(state.tables.value);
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

class _Templates extends StatelessWidget {
  const _Templates({required this.state});

  final WorkspaceState state;

  static const _section = 'templates';

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.templates.changed,
      state.folded,
      state.open,
    ]),
    builder: (context, _) {
      final templates = state.templates.listed;
      if (templates.isEmpty) {
        return const SliverToBoxAdapter(child: SizedBox.shrink());
      }
      final folded = state.folded.value.contains(_section);
      final opened = state.open.value;
      final holding = opened == null || opened.area.isEmpty
          ? null
          : state.templates.holding(opened.area, opened.page);
      final rows = [
        for (final template in templates) ...[
          _template(context, template, opened?.page),
          if (template.id == holding)
            ..._inside(template.area!, template.id, opened?.page),
        ],
      ];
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
              itemCount: rows.length,
              itemBuilder: (context, index) => rows[index],
            ),
        ],
      );
    },
  );

  void _pick(BuildContext context, BridgeTemplateEntry template) {
    final area = state.shownArea;
    if (area == null) return;
    unawaited(
      showTemplatePicker(context, state, area: area, template: template.id),
    );
  }

  Widget _template(
    BuildContext context,
    BridgeTemplateEntry template,
    String? opened,
  ) {
    final area = template.area;
    void open() => area == null
        ? _pick(context, template)
        : state.open.value = OpenPage(area, template.id);
    return RowMenu(
      key: ValueKey('template ${template.id}'),
      actions: [
        if (area != null) ...[openInNewTab(context, open), null],
        RowAction('New Page from template', () {
          final into = area ?? state.shownArea;
          if (into == null) return;
          unawaited(state.templates.make(into, template));
        }),
        if (area == null)
          RowAction('Edit template', () {
            final into = state.shownArea;
            if (into == null) return;
            unawaited(state.templates.edit(template, into));
          })
        else
          RowAction(
            'Duplicate',
            () => unawaited(state.duplicatePage(template.id)),
          ),
        null,
        RowAction(
          'Delete template',
          () => unawaited(
            area == null
                ? state.templates.remove(template)
                : deletePageAsked(context, state, area, template.id),
          ),
          danger: true,
        ),
      ],
      builder: (context, menu, _) => _TemplateRow(
        icon: template.icon,
        title: template.title,
        fallback: LucideIcons.filePlus,
        selected: opened == template.id,
        onOpen: open,
        trailing: menu,
      ),
    );
  }

  List<Widget> _inside(String area, String template, String? opened) {
    final branch = state.branchOf(area, template);
    final depths = {template: 0};
    return [
      for (final page in state.pages(area).value)
        if (page.id != template && branch.contains(page.id))
          _TemplateRow(
            key: ValueKey(page.id),
            icon: page.icon,
            title: page.title,
            depth: depths[page.id] = (depths[page.parent] ?? 0) + 1,
            selected: opened == page.id,
            onOpen: () => state.open.value = OpenPage(area, page.id),
          ),
    ];
  }
}

class _TemplateRow extends StatelessWidget {
  const _TemplateRow({
    super.key,
    required this.icon,
    required this.title,
    required this.selected,
    required this.onOpen,
    this.fallback = LucideIcons.file,
    this.depth = 0,
    this.trailing,
  });

  final String icon;
  final String title;
  final IconData fallback;
  final bool selected;
  final int depth;
  final VoidCallback onOpen;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) => _RowShell(
    selected: selected,
    onOpen: onOpen,
    depth: depth,
    children: [
      const SizedBox(width: 12 + WsMetrics.space2),
      SizedBox(
        width: 18,
        child: Center(child: PageIcon(icon, fallback: fallback)),
      ),
      const SizedBox(width: WsMetrics.space3),
      Expanded(
        child: Text(
          title.isEmpty ? untitled : title,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: _rowText(context, selected: selected),
        ),
      ),
      ?trailing,
    ],
  );
}

class _RowShell extends StatelessWidget {
  const _RowShell({
    required this.selected,
    required this.onOpen,
    this.depth = 0,
    required this.children,
  });

  final bool selected;
  final VoidCallback onOpen;
  final int depth;
  final List<Widget> children;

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

class _TableRow extends StatelessWidget {
  const _TableRow({
    super.key,
    required this.table,
    required this.selected,
    required this.onOpen,
  });

  final BridgeTable table;
  final bool selected;
  final VoidCallback onOpen;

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
            overflow: TextOverflow.ellipsis,
            style: _rowText(context, selected: selected),
          ),
        ),
      ],
    );
  }
}

class _Area extends StatefulWidget {
  const _Area({
    super.key,
    required this.state,
    required this.area,
    this.sessions,
    this.underRow = false,
  });

  final WorkspaceState state;
  final SessionState? sessions;
  final BridgeArea area;
  final bool underRow;

  @override
  State<_Area> createState() => _AreaState();
}

class _AreaState extends State<_Area> {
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
    if (inside.isEmpty && source.kind == BridgeSourceKind.repository) {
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
    final folder = inside.isEmpty
        ? source.kind == BridgeSourceKind.folder
        : true;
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
        onOpen: () => widget.state.open.value = OpenPage.source(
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
            onOpen: () => widget.state.open.value = OpenPage.source(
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
                  for (final template in widget.state.templates.own)
                    MenuRow(
                      key: ValueKey('new from ${template.id}'),
                      leading: PageIcon(template.icon),
                      label: template.title.isEmpty ? untitled : template.title,
                      detail: 'Template',
                      onTap: () => choose(
                        () => unawaited(
                          widget.state.templates.make(widget.area.id, template),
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
            listenable: Listenable.merge([
              widget.state.pages(widget.area.id),
              widget.state.sources(widget.area.id),
              widget.state.open,
              widget.state.repositoryLists.stuckSources,
            ]),
            builder: (context, _) {
              final tree = widget.state.visiblePages(widget.area.id);
              final opened = widget.state.open.value;
              final open = opened?.page;
              final parents = {for (final page in tree) page.id: page.parent};
              final depths = <String, int>{};
              final rows = <Widget>[];
              final sources = widget.state.sources(widget.area.id).value;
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
                    onDuplicate: () =>
                        unawaited(widget.state.duplicatePage(page.id)),
                    onSaveAsTemplate: () => unawaited(
                      saveAsTemplate(context, widget.state, page.id),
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

class _PageRow extends StatelessWidget {
  const _PageRow({
    super.key,
    required this.page,
    required this.depth,
    required this.nests,
    required this.expanded,
    required this.selected,
    required this.reviews,
    required this.onOpen,
    required this.onToggle,
    required this.onAddInside,
    required this.onDuplicate,
    required this.onSaveAsTemplate,
    required this.onAddSourceInside,
    required this.onRename,
    required this.onDelete,
    required this.accepts,
    required this.onAfter,
    required this.onDropped,
  });

  final BridgePage page;
  final int depth;
  final bool nests;
  final bool expanded;
  final bool selected;
  final ValueListenable<List<BridgePending>> reviews;
  final VoidCallback onOpen;
  final VoidCallback onToggle;
  final VoidCallback onAddInside;
  final VoidCallback onDuplicate;
  final VoidCallback onSaveAsTemplate;
  final VoidCallback onAddSourceInside;
  final VoidCallback onRename;
  final VoidCallback onDelete;
  final bool Function(_RowDrag) accepts;
  final ValueChanged<_RowDrag> onAfter;
  final ValueChanged<_RowDrag> onDropped;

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
        RowAction('Save as template', onSaveAsTemplate),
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
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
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
              overflow: TextOverflow.ellipsis,
              style: _rowText(context, selected: selected),
            ),
          ),
          ValueListenableBuilder(
            valueListenable: reviews,
            builder: (context, pending, _) {
              final count = pending
                  .where((item) => item.pages.contains(page.id))
                  .length;
              if (count == 0) return const SizedBox.shrink();
              return ReviewCount(
                key: ValueKey('review count ${page.id}'),
                count: count,
                label: '${plural(count, 'agent change')} to review',
              );
            },
          ),
          _AddInside(shown: shown, onAdd: onAddInside),
          menu,
        ],
      ),
    );
  }
}

class _AddInside extends StatefulWidget {
  const _AddInside({required this.shown, required this.onAdd});

  final bool shown;
  final VoidCallback onAdd;

  @override
  State<_AddInside> createState() => _AddInsideState();
}

class _AddInsideState extends State<_AddInside> {
  var _focused = false;

  @override
  Widget build(BuildContext context) => Opacity(
    opacity: widget.shown || _focused ? 1 : 0,
    alwaysIncludeSemantics: true,
    child: Tooltip(
      message: 'Add a Page inside',
      child: InkWell(
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        onFocusChange: (focused) => setState(() => _focused = focused),
        onTap: widget.onAdd,
        child: Padding(
          padding: const EdgeInsets.all(WsMetrics.space1),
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

class _RowDrag {
  const _RowDrag(this.id, this.name, {this.page = false});

  final String id;
  final String name;
  final bool page;
}

bool _within(String page, String target, Map<String, String?> parents) {
  for (String? at = target; at != null; at = parents[at]) {
    if (at == page) return true;
  }
  return false;
}

class _DropTarget extends StatelessWidget {
  const _DropTarget({
    required this.inside,
    required this.accepts,
    required this.onDropped,
    required this.child,
  });

  final bool inside;
  final bool Function(_RowDrag) accepts;
  final ValueChanged<_RowDrag> onDropped;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return DragTarget<_RowDrag>(
      onWillAcceptWithDetails: (details) => accepts(details.data),
      onAcceptWithDetails: (details) => onDropped(details.data),
      builder: (context, candidates, _) => Stack(
        clipBehavior: Clip.none,
        children: [
          child,
          if (candidates.isNotEmpty && inside)
            Positioned.fill(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  border: Border.all(color: ws.accent),
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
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

class _DragFeedback extends StatelessWidget {
  const _DragFeedback({required this.name});

  final String name;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: MaterialType.transparency,
      child: Opacity(
        opacity: 0.8,
        child: Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space1,
          ),
          decoration: BoxDecoration(
            color: ws.accentSubtle,
            border: Border.all(color: ws.accent),
            borderRadius: BorderRadius.circular(WsMetrics.radius),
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
