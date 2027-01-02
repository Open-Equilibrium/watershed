import 'dart:async';
import 'dart:math' show max;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderSliver;
import 'package:flutter/services.dart';

import '../agent/session_menus.dart';
import '../agent/side_row.dart';
import '../agent/tabs/tab_label.dart';
import '../agent/tabs/tab_place.dart';
import '../controls.dart';
import '../format.dart' show plural;
import '../kept_looks.dart';
import '../menu.dart';
import '../rust/api/source.dart';
import '../rust/api/workspace.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import '../while_shown.dart';
import 'agent_review.dart' show ReviewCount;
import 'area_heading.dart';
import 'chooser.dart';
import 'ignored_files.dart';
import 'import_files.dart';
import 'lookup.dart';
import 'open_aside.dart';
import 'page_delete.dart';
import 'page_icon.dart';
import 'paste.dart' show writeClipboard;
import 'repository_source_actions.dart';
import 'section/section_links.dart' show tableLink;
import 'source_kind.dart'
    show sourceDeletedForGood, sourceIcon, sourceListIcon, sourceListName;
import 'start_choices.dart';
import 'workspace_general.dart';
import 'workspace_state.dart';

part 'favorite_rows.dart';
part 'source_row.dart';
part 'library_files.dart';
part 'library_rows.dart';

const untitled = 'Untitled';

class const Explorer({
  super.key,
  required final WorkspaceState state,
  final bool underRow = false,
  final SessionState? sessions,
}) extends StatefulWidget {
  @override
  State<Explorer> createState() => _ExplorerState();
}

enum _Kind(final String label) {
  page('Pages'),
  table('Tables'),
  source('Sources'),
  file('Files'),
}

class _ExplorerState() extends State<Explorer> {
  _Kind? _only;

  void _filter(_Kind? kind) {
    setState(() => _only = kind == _only ? null : kind);
    final position = Scrollable.of(context).position;
    position.jumpTo(0);
  }

  @override
  Widget build(BuildContext context) => Focus(
    includeSemantics: false,
    canRequestFocus: false,
    onKeyEvent: (_, event) {
      if (_only == null ||
          event is! KeyDownEvent ||
          event.logicalKey != .escape) {
        return .ignored;
      }
      _filter(null);
      return .handled;
    },
    child: WhileShown(
      listenable: widget.state.areas,
      builder: (context) => SliverMainAxisGroup(
        slivers: [
          SliverToBoxAdapter(child: _filters(context)),
          _Favorites(state: widget.state, underRow: widget.underRow),
          for (final (index, area) in widget.state.areas.value.indexed)
            _Area(
              key: ValueKey(area.id),
              state: widget.state,
              sessions: widget.sessions,
              area: area,
              only: _only,
              underRow: widget.underRow && index == 0,
            ),
        ],
      ),
    ),
  );

  Widget _filters(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const .fromSTEB(
        WsMetrics.space1,
        WsMetrics.space2,
        WsMetrics.space1,
        0,
      ),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          for (final kind in _Kind.values)
            Expanded(
              flex: kind.label.length,
              child: InkButton(
                selected: _only == kind,
                onTap: () => _filter(kind),
                borderRadius: .circular(WsMetrics.radius),
                child: Container(
                  height: 26,
                  alignment: .center,
                  decoration: BoxDecoration(
                    color: _only == kind ? ws.key : null,
                    border: .all(
                      color: _only == kind ? ws.key : ws.borderStrong,
                    ),
                    borderRadius: .circular(WsMetrics.radius),
                  ),
                  child: OneLine(
                    kind.label,
                    compactStyle(
                      _only == kind ? ws.onKey : ws.text,
                      _only == kind ? WsMetrics.fwSemibold : null,
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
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
          child: OneLine(
            text,
            captionStyle(ws.textMuted, weight: WsMetrics.fwSemibold),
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
                    : InkButton(
                        label: '${folded! ? 'Unfold' : 'Fold'} $text',
                        expanded: !folded,
                        key: Key('fold $text'),
                        onTap: onToggle,
                        child: ExcludeSemantics(child: label),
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

class const _RowShell({
  required final Widget icon,
  required final String title,
  final bool source = false,
  required final bool selected,
  required final VoidCallback? onOpen,
  final int depth = 0,
  final String? place,
  final String? kind,
  final bool? expanded,
  final VoidCallback? onToggle,
  final VoidCallback? onRename,
  final List<Widget> children = const [],
}) extends StatefulWidget {
  @override
  State<_RowShell> createState() => _RowShellState();
}

class _RowShellState() extends State<_RowShell> {
  final _node = _RowNode();

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  KeyEventResult _press(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || !_node.hasPrimaryFocus) return .ignored;
    if (HardwareKeyboard.instance.logicalKeysPressed.length != 1) {
      return .ignored;
    }
    final key = event.logicalKey;
    if (key == .f2 && widget.onRename != null) {
      widget.onRename!();
      return .handled;
    }
    if ((key == .arrowRight && widget.expanded == false) ||
        (key == .arrowLeft && widget.expanded == true)) {
      widget.onToggle?.call();
      return .handled;
    }
    final down =
        key == .arrowDown || key == .arrowRight && widget.expanded == true;
    final parent = key == .arrowLeft && widget.depth > 0;
    if (!down && !parent && key != .arrowUp) return .ignored;
    final here = _node.offset.dy;
    _RowNode? next;
    var nearest = double.infinity;
    for (final other in FocusScope.of(
      context,
    ).descendants.whereType<_RowNode>()) {
      if (!other.canRequestFocus || (parent && other.depth >= widget.depth)) {
        continue;
      }
      final distance = (other.offset.dy - here) * (down ? 1 : -1);
      if (distance > 0 && distance < nearest) {
        next = other;
        nearest = distance;
      }
    }
    if (next != null) {
      next.requestFocus();
      unawaited(
        Scrollable.ensureVisible(
          next.context!,
          alignmentPolicy: down ? .keepVisibleAtEnd : .keepVisibleAtStart,
        ),
      );
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final _RowShell(
      :selected,
      :depth,
      :expanded,
      :onToggle,
      :kind,
      :title,
      :icon,
      :place,
      :source,
      :children,
      :onOpen,
    ) = widget;
    _node
      ..depth = depth
      ..selected = selected;
    final row = Container(
      height: place == null ? WsMetrics.rowSide : _twoLines,
      padding: EdgeInsetsDirectional.only(
        start:
            sideInset +
            (depth <= 3 ? depth * 18.0 : 54 + 48 * (depth - 3) / (depth + 3)),
        end: sideInset,
      ),
      child: Row(
        children: [
          _Disclosure(
            expanded != null,
            expanded ?? false,
            onToggle ?? _noAction,
            source: source,
          ),
          SizedBox(width: 18, child: Center(child: icon)),
          const SizedBox(width: WsMetrics.space3),
          _Label(titled(title), selected, place),
          ...children,
        ],
      ),
    );
    if (onOpen == null) return row;
    return FocusTraversalGroup(
      child: Focus(
        canRequestFocus: false,
        onKeyEvent: _press,
        child: Semantics(
          container: true,
          child: Shortcuts(
            shortcuts: activateKeys,
            child: OpensRow(
              onOpen: onOpen,
              builder: (context, onTap) => InkButton(
                label: [?kind, 'Level ${depth + 1}'].join(', '),
                selected: selected,
                expanded: expanded,
                focusNode: _node,
                onTap: () {
                  _node.requestFocus();
                  onTap();
                },
                customBorder: sideRowShape,
                child: selected ? SoftStart(child: row) : row,
              ),
            ),
          ),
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

class const _ToReview({
  required final String of,
  required final WorkspaceState state,
  required final bool table,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => WhileShown(
    listenable: state.reviews,
    builder: (context) {
      final count = state.reviewCount(of, table: table);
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
  required final _Kind? only,
  final SessionState? sessions,
  final bool underRow = false,
}) extends StatefulWidget {
  @override
  State<_Area> createState() => _AreaState();
}

class _Listing(var BridgeFolder? folder);

class _AreaState() extends State<_Area> {
  Set<String> get _expanded =>
      widget.state.unfolded.putIfAbsent(widget.area.id, () => {});
  final _folders = <String, _Listing>{};
  Set<String> _followed = const {};
  final _looks = KeptLooks<String>();

  String _key(String source, String inside) => 'source:$source:$inside';

  void _forget(String source, [Iterable<String> shown = const []]) {
    final keep = {for (final inside in shown) _key(source, inside)};
    final prefix = _key(source, '');
    _folders.removeWhere(
      (key, _) => key.startsWith(prefix) && !keep.contains(key),
    );
  }

  Future<void> _unfold(String source, String inside) async {
    final key = _key(source, inside);
    final opening = !_expanded.remove(key);
    if (opening) _expanded.add(key);
    widget.state.saveLayout();
    _follow(source);
    if (opening) return _rereadOpen(source);
    if (mounted) setState(() {});
  }

  List<String> _shownFolders(String source) {
    final prefix = _key(source, '');
    bool shown(String inside) =>
        _expanded.contains('$prefix$inside') &&
        (inside.isEmpty ||
            shown(inside.substring(0, max(0, inside.lastIndexOf('/')))));
    return [
      for (final key in _expanded)
        if (key.startsWith(prefix))
          if (key.substring(prefix.length) case final inside when shown(inside))
            inside,
    ];
  }

  void _follow(String source) {
    final shown = _shownFolders(source);
    final files = widget.state.sourceFiles;
    final by = (this, source);
    _forget(source, shown);
    if (shown.isEmpty) return files.hide(by);
    files.show(by, source, shown, (dirty) => _rereadOpen(source, dirty));
  }

  void _followSources() {
    final state = widget.state;
    final here = {
      for (final source in state.placedSources(widget.area.id).value)
        if (!source.gone) source.id,
    };
    for (final source in _followed.difference(here)) {
      _forget(source);
      state.sourceFiles.hide((this, source));
    }
    for (final source in here.difference(_followed)) {
      _follow(source);
      unawaited(_rereadOpen(source));
    }
    _followed = here;
  }

  void _unfollowSources(WorkspaceState state) {
    _folders.clear();
    for (final source in _followed) {
      state.sourceFiles.hide((this, source));
    }
    _followed = const {};
  }

  Future<void> _rereadOpen(String source, [Set<String>? dirty]) async {
    final pending = <String, _Listing>{};
    for (final inside in _shownFolders(source)) {
      if (dirty != null && !dirty.contains(inside)) continue;
      final key = _key(source, inside);
      pending[inside] = _folders[key] = _Listing(_folders[key]?.folder);
    }
    for (final MapEntry(key: inside, value: listing) in pending.entries) {
      if (_folders[_key(source, inside)] != listing) continue;
      try {
        listing.folder = await widget.state.workspace.sourceFolder(
          sourceId: source,
          inside: inside,
        );
      } on Object catch (error) {
        if (mounted) widget.state.readFailed(error);
      }
    }
    if (mounted) setState(() {});
  }

  void _expand(String? parent) {
    if (parent != null && _expanded.add(parent)) {
      setState(widget.state.saveLayout);
    }
  }

  void _toggle(String id) => setState(() {
    if (!_expanded.remove(id)) _expanded.add(id);
    widget.state.saveLayout();
  });

  void _sourceRows(
    void Function(String, Widget Function()) add,
    BridgeSource source,
    String inside,
    int depth,
    OpenPage? opened, {
    bool? isFolder,
    String? place,
  }) {
    final key = _key(source.id, inside);
    final drag = _RowDrag(
      OpenPage.ofSource(widget.area.id, source.id, source.kind),
      source.name,
      widget.area.id,
    );
    final moves = [widget.state.favorites.action(drag.target), ..._moves(drag)];
    void after(_RowDrag other) =>
        _move(other, parent: source.parent, after: source.id);
    if (source.gone) {
      add(
        key,
        () => _dropped(
          RowMenu(
            key: ValueKey(key),
            actions: [
              RowAction(
                'Delete',
                () => unawaited(widget.state.removeSource(source.id)),
                danger: true,
              ),
            ],
            builder: (context, menu, shown) => _SourceRow(
              name: sourceDeletedForGood,
              place: place,
              icon: LucideIcons.file,
              depth: depth,
              onOpen: null,
              menu: menu,
            ),
          ),
        ),
      );
      return;
    }
    if (inside.isEmpty && source.kind == .repository) {
      final unfolded = _expanded.contains('repository:${source.id}');
      add(
        key,
        () => _dropped(
          _RepositorySourceRow(
            key: ValueKey('repository:${source.id}'),
            state: widget.state,
            sessions: widget.sessions,
            area: widget.area.id,
            source: source,
            moves: moves,
            drag: drag,
            onDropped: after,
            place: place,
            depth: depth,
            expanded: unfolded,
            onToggle: () => _toggle('repository:${source.id}'),
          ),
        ),
      );
      if (unfolded && place == null) {
        for (final row in repositoryListRows(
          area: widget.area.id,
          source: source,
          depth: depth + 1,
          opened: opened,
          open: (page) => widget.state.open.value = page,
        )) {
          add('$key:${row.key}', () => _dropped(row));
        }
      }
      return;
    }
    final folder = isFolder ?? source.kind == .folder;
    final name = inside.isEmpty ? source.name : inside.split('/').last;
    final expanded = _expanded.contains(key);
    final selected = opened?.source == source.id && opened?.inside == inside;
    add(
      key,
      () => _looks(
        key,
        (
          source,
          depth,
          expanded,
          selected,
          place,
          widget.state.favorites.has(drag.target),
        ),
        (_) {
          void open() => widget.state.open.value = .source(
            widget.area.id,
            source.id,
            inside: inside,
          );
          return _dropped(
            RowMenu(
              actions: [
                openInNewTab(context, open),
                if (inside.isEmpty) ...moves,
              ],
              builder: (_, menu, shown) => _SourceRow(
                key: ValueKey(key),
                name: name,
                icon: sourceIcon(name, folder: folder),
                depth: depth,
                folder: folder && place == null,
                expanded: expanded,
                selected: selected,
                onOpen: open,
                onToggle: () => unawaited(_unfold(source.id, inside)),
                drag: inside.isEmpty ? drag : null,
                onDropped: after,
                menu: Align(widthFactor: shown ? 1 : 0, child: menu),
                place: place,
              ),
            ),
          );
        },
      ),
    );
    if (!folder || !expanded || place != null) return;
    final listed = _folders[key]?.folder;
    if (listed == null) return;
    for (final entry in listed.entries) {
      final path = inside.isEmpty ? entry.name : '$inside/${entry.name}';
      _sourceRows(add, source, path, depth + 1, opened, isFolder: entry.folder);
    }
    if (listed.ignored.isEmpty) return;
    add(
      '$key:ignored',
      () => _dropped(
        _SourceRow(
          name: '${listed.ignored.length} ignored',
          icon: LucideIcons.eyeOff,
          depth: depth + 1,
          onOpen: () => showIgnored(
            context,
            widget.state,
            source.id,
            inside,
            listed.ignored,
          ),
        ),
      ),
    );
  }

  var _dropsOver = 0;

  Widget _dropped(Widget child) => ImportDrop(
    state: widget.state,
    area: widget.area.id,
    onOver: (over) => setState(() => _dropsOver += over ? 1 : -1),
    child: child,
  );

  final _list = GlobalKey();
  bool _returning = false;
  OpenPage? _revealed;
  late Listenable _changes;
  void _listen() {
    _revealed = null;
    _changes = Listenable.merge([
      widget.state.open,
      widget.state.tables,
      widget.state.pages(widget.area.id),
      widget.state.placedSources(widget.area.id),
    ]);
    _changes
      ..addListener(_revealOpen)
      ..addListener(_followSources);
    _revealOpen();
    _followSources();
  }

  void _unlisten(WorkspaceState state) {
    _changes
      ..removeListener(_revealOpen)
      ..removeListener(_followSources);
    _unfollowSources(state);
  }

  @override
  void initState() {
    super.initState();
    _listen();
  }

  @override
  void didUpdateWidget(_Area old) {
    super.didUpdateWidget(old);
    if (old.only != widget.only) {
      _looks.clear();
      _returning = widget.only == null;
      if (_returning) {
        _revealed = null;
        _revealOpen();
      }
    }
    if (widget.state != old.state || widget.area.id != old.area.id) {
      _unlisten(old.state);
      _listen();
      _looks.clear();
    }
  }

  @override
  void dispose() {
    _unlisten(widget.state);
    super.dispose();
  }

  void _revealOpen() {
    if (!mounted) return;
    final open = widget.state.open.value;
    if (open == _revealed || widget.state.favorites.selected) return;
    _revealed = null;
    if (open == null) return;
    final state = widget.state;
    final area = widget.area.id;
    final table = state.tables.value.byId(open.table ?? open.rowOf);
    if ((table?.area ?? open.area) != area) return;
    if (table != null
        ? table.template != null || state.placement(table) == null
        : open.source != null
        ? state.placedSources(area).value.byId(open.source) == null
        : state.visiblePages(area).byId(open.page) == null) {
      return;
    }
    _revealed = open;
    if (state.folded.value.contains(area)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted &&
            state.open.value == open &&
            !state.favorites.selected &&
            state.folded.value.contains(area)) {
          state.toggleFold(area);
        }
      });
    }
    final parents = {for (final p in state.pages(area).value) p.id: p.parent};
    final parent = table != null
        ? state.placement(table)?.parent
        : open.source != null
        ? state.placedSources(area).value.byId(open.source)?.parent
        : parents[open.page];
    var changed = false;
    for (var at = parent; at != null; at = parents[at]) {
      if (_expanded.add(at)) changed = true;
    }
    if (changed) setState(state.saveLayout);
  }

  void _returnTo(int index) {
    _returning = false;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.only != null) return;
      final list = _list.currentContext?.findRenderObject() as RenderSliver?;
      if (list == null) return;
      final position = Scrollable.of(context).position;
      final bottom =
          list.constraints.precedingScrollExtent +
          (index + 1) * WsMetrics.rowSide;
      void focus() {
        if (!mounted || widget.only != null) return;
        FocusScope.of(context).descendants
            .whereType<_RowNode>()
            .where((node) => node.selected)
            .firstOrNull
            ?.requestFocus();
      }

      if (bottom > position.viewportDimension) {
        position.jumpTo(
          (bottom - position.viewportDimension / 2).clamp(
            0,
            position.maxScrollExtent,
          ),
        );
        WidgetsBinding.instance.addPostFrameCallback((_) => focus());
      } else {
        focus();
      }
    });
  }

  void _move(
    _RowDrag dragged, {
    String? parent,
    String? after,
    String? afterTable,
    bool first = false,
  }) {
    if (dragged.area != widget.area.id) return;
    _expand(parent);
    unawaited(
      dragged.kind == .source
          ? widget.state.moveSource(dragged.id, parent: parent, after: after)
          : widget.state.moveEntry(
              dragged.id,
              parent: parent,
              after: after,
              afterTable: afterTable,
              first: first,
              table: dragged.kind == .table,
            ),
    );
  }

  List<RowAction> _moves(_RowDrag item) => [
    RowAction('Move to…', () => unawaited(_chooseMove(item))),
    RowAction('Move after…', () => unawaited(_chooseMove(item, after: true))),
    if (item.kind != .source)
      RowAction(
        'Move to start of…',
        () => unawaited(_chooseMove(item, first: true)),
      ),
  ];

  Future<void> _chooseMove(
    _RowDrag item, {
    bool after = false,
    bool first = false,
  }) async {
    final area = widget.area.id;
    final state = widget.state;
    final branch = item.kind == .page
        ? state.branchOf(area, item.id)
        : const <String>{};
    final source = after && item.kind == .source;
    target(
      String id,
      String name,
      String? parent, {
      String icon = '',
      bool table = false,
    }) =>
        (id: id, name: titled(name), parent: parent, icon: icon, table: table);
    final targets = [
      if (source)
        for (final s in state.placedSources(area).value)
          if (!s.gone && s.id != item.id) target(s.id, s.name, s.parent),
      if (!source)
        for (final p in state.visiblePages(area))
          if (!branch.contains(p.id))
            target(p.id, p.title, p.parent, icon: p.icon),
      if (after && !source)
        for (final t in state.tables.value)
          if (t.area == area &&
              t.id != item.id &&
              t.app == null &&
              t.template == null &&
              state.placement(t)?.row == null &&
              !branch.contains(state.placement(t)?.parent))
            target(
              t.id,
              t.name,
              state.placement(t)?.parent,
              icon: t.icon,
              table: true,
            ),
    ];
    final relation = after
        ? 'after'
        : first
        ? 'to start of'
        : 'to';
    final picked = await chooseOne(
      context,
      dialogKey: Key(after ? 'move after' : 'move library entry'),
      searchKey: Key(after ? 'find sibling' : 'find destination'),
      search: 'Move “${titled(item.name)}” $relation…',
      none: after ? 'No other entries' : 'No Pages',
      items: targets,
      withNew: !after,
      heading: after ? widget.area.name : 'Pages',
      label: (p) => p?.name ?? widget.area.name,
      detail: (p) => state.pagePath(area, p.parent),
      icon: (p) => p == null
          ? const Icon(LucideIcons.arrowUp, size: WsMetrics.iconSm)
          : PageIcon(
              p.icon,
              fallback: p.table ? LucideIcons.table : LucideIcons.file,
            ),
      rowKey: (p) => ValueKey(p?.id ?? area),
    );
    if (!mounted || picked == null) return;
    final chosen = picked.item;
    _move(
      item,
      parent: after ? chosen?.parent : chosen?.id,
      first: first,
      after: after && chosen?.table == false ? chosen?.id : null,
      afterTable: chosen?.table == true ? chosen?.id : null,
    );
  }

  void _addSource(String parent, {bool folder = false}) {
    _expand(parent);
    unawaited(
      widget.state.pickSource(widget.area.id, parent: parent, folder: folder),
    );
  }

  bool _within(String page, String target) {
    final parents = {
      for (final known in widget.state.pages(widget.area.id).value)
        known.id: known.parent,
    };
    for (String? at = target; at != null; at = parents[at]) {
      if (at == page) return true;
    }
    return false;
  }

  void _newPage({String? parent}) {
    if (widget.state.folded.value.contains(widget.area.id)) {
      widget.state.toggleFold(widget.area.id);
    }
    _expand(parent);
    widget.state.newPage(widget.area.id, parent: parent);
  }

  @override
  Widget build(BuildContext context) => WhileShown(
    listenable: widget.state.folded,
    builder: (_) =>
        _build(folded: widget.state.folded.value.contains(widget.area.id)),
  );

  Widget _build({required bool folded}) {
    return SliverMainAxisGroup(
      slivers: [
        SliverToBoxAdapter(
          child: _dropped(
            AreaHeading(
              area: widget.area,
              adds: AreaAdditions(
                widget.state,
                area: widget.area.id,
                sessions: widget.sessions,
              ),
              folded: folded,
              dropping: _dropsOver > 0,
              underRow: widget.underRow,
              onNewPage: _newPage,
            ),
          ),
        ),
        if (!folded)
          WhileShown(
            listenable: .merge([
              widget.state.pages(widget.area.id),
              widget.state.placedSources(widget.area.id),
              widget.state.open,
              widget.state.favorites,
              widget.state.tables,
              if (widget.only != null) widget.state.rowPages,
              widget.state.apps,
              widget.state.repositoryLists.stuckSources,
            ]),
            builder: (_) {
              final state = widget.state;
              final area = widget.area.id;
              final tree = state.visiblePages(area);
              final sources = state.placedSources(area).value;
              final tables = [
                for (final t in state.tables.value)
                  if (t.area == area && t.template == null) t,
              ];
              final opened = state.favorites.selected ? null : state.open.value;
              final rows = <Widget Function()>[];
              final positions = <Key, int>{};
              void keep(String id, Widget Function() build) {
                final key = ValueKey(id);
                positions[key] = rows.length;
                rows.add(() => KeyedSubtree(key: key, child: build()));
              }

              String path(String? parent) =>
                  state.pagePath(area, parent, includeArea: parent == null);

              final only = widget.only;
              if (only == .file) {
                return _Files(
                  key: ValueKey(
                    [for (final source in sources) source.id].join(' '),
                  ),
                  state: state,
                  area: area,
                  sources: sources,
                  row: (source, inside) {
                    late final Widget Function() row;
                    final folders = inside.split('/')..removeLast();
                    _sourceRows(
                      (_, build) => row = build,
                      source,
                      inside,
                      0,
                      opened,
                      isFolder: false,
                      place: inside.isEmpty
                          ? path(source.parent)
                          : [source.name, ...folders].join(' › '),
                    );
                    return row();
                  },
                );
              }
              final groups = only == null
                  ? _groups(state, area, tree, tables, sources)
                  : const <String?, List<Object>>{};
              void add(Object entry, int depth) {
                if (entry is BridgeSource) {
                  if (_returning && opened?.source == entry.id) {
                    _returnTo(rows.length);
                  }
                  _sourceRows(
                    keep,
                    entry,
                    '',
                    depth,
                    opened,
                    place: only == null ? null : path(entry.parent),
                  );
                  return;
                }
                final page = entry is BridgePage ? entry : null;
                final table = entry is BridgeTable ? entry : null;
                final id = page?.id ?? table!.id;
                final nests = only == null && groups.containsKey(id);
                final expanded = nests && _expanded.contains(id);
                final selected =
                    id == (opened?.table ?? opened?.rowOf ?? opened?.page);
                if (_returning && selected) _returnTo(rows.length);
                keep(id, () {
                  final placement = table == null
                      ? null
                      : state.placement(table);
                  final parent = page?.parent ?? placement?.parent;
                  final place = only == null
                      ? null
                      : placement?.row != null
                      ? state.tablePath(table!, area: false)
                      : path(parent);
                  return _looks(
                    id,
                    (
                      entry,
                      parent,
                      depth,
                      nests,
                      expanded,
                      selected,
                      place,
                      state.apps.value,
                      state.favorites.value,
                    ),
                    (context) => _dropped(
                      _entry(
                        context,
                        page,
                        table,
                        depth,
                        place,
                        selected,
                        nests ? expanded : null,
                      ),
                    ),
                  );
                });
              }

              if (only == null) {
                for (final (item, depth) in _walk(groups, null, 0, _expanded)) {
                  add(item, depth);
                }
              } else {
                final List<Object> list = switch (only) {
                  _Kind.page => tree,
                  _Kind.table => tables,
                  _Kind.source => sources.toList(),
                  _Kind.file => const [],
                };
                String name(Object item) => switch (item) {
                  BridgePage p => titled(p.title),
                  BridgeTable t => titled(t.name),
                  BridgeSource s => s.gone ? sourceDeletedForGood : s.name,
                  _ => '',
                };
                list.sort(
                  (a, b) =>
                      name(a).toLowerCase().compareTo(name(b).toLowerCase()),
                );
                for (final item in list) {
                  add(item, 0);
                }
              }
              _returning = false;
              return OneStop(
                child: SliverFixedExtentList.builder(
                  key: _list,
                  itemExtent: only == null ? WsMetrics.rowSide : _twoLines,
                  findChildIndexCallback: (key) => positions[key],
                  itemCount: rows.length,
                  itemBuilder: (_, index) => rows[index](),
                ),
              );
            },
          ),
      ],
    );
  }
}

const _twoLines = 42.0;

Iterable<(Object, int)> _walk(
  Map<String?, List<Object>> groups,
  String? root,
  int depth,
  Set<String> expanded,
) sync* {
  for (final entry in groups[root] ?? const []) {
    yield (entry, depth);
    if (entry is BridgePage && expanded.contains(entry.id)) {
      yield* _walk(groups, entry.id, depth + 1, expanded);
    }
  }
}

Map<String?, List<Object>> _groups(
  WorkspaceState state,
  String area,
  List<BridgePage> pages,
  Iterable<BridgeTable> tables,
  List<BridgeSource> sources,
) {
  final groups = <String?, List<Object>>{};
  final known = <String, Object>{
    for (final page in pages) page.id: page,
    for (final table in tables) table.id: table,
  };
  for (final place in state.placements(area)) {
    final entry = known[place.id];
    if (place.row == null && entry != null) {
      (groups[place.parent] ??= []).add(entry);
    }
  }
  for (final source in sources) {
    (groups[source.parent] ??= []).add(source);
  }
  return groups;
}

class const _RowDrag(
  final OpenPage target,
  final String name,
  final String area, {
  final bool favorite = false,
}) {
  String get id => target.table ?? target.source ?? target.page;
  _Kind get kind => target.table != null
      ? .table
      : target.source != null
      ? .source
      : .page;
}

class const _DropTarget({
  required final bool inside,
  required final bool Function(_RowDrag) accepts,
  required final ValueChanged<_RowDrag> onDropped,
  final String? refusal,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return DragTarget<_RowDrag>(
      onWillAcceptWithDetails: (details) => accepts(details.data),
      onAcceptWithDetails: (details) => onDropped(details.data),
      builder: (context, candidates, rejected) => Stack(
        clipBehavior: .none,
        children: [
          child,
          if (rejected.isNotEmpty && refusal != null)
            Positioned.fill(
              child: Told(
                refusal!,
                child: ColoredBox(
                  color: ws.chrome,
                  child: OneLine(refusal!, smallStyle(ws.warning)),
                ),
              ),
            ),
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

class const TrashDrop({
  super.key,
  required final WorkspaceState state,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DragTarget<_RowDrag>(
    onWillAcceptWithDetails: (details) => details.data.kind == .page,
    onAcceptWithDetails: (details) => unawaited(
      deletePageAsked(context, state, details.data.area, details.data.id),
    ),
    builder: (context, candidates, _) => DecoratedBox(
      decoration: roundedBox(candidates.isEmpty ? null : context.ws.selected),
      child: child,
    ),
  );
}
