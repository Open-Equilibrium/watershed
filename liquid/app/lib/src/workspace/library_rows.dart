part of 'explorer.dart';

extension on _AreaState {
  Widget _entry(
    BuildContext context,
    BridgePage? page,
    BridgeTable? table,
    int depth,
    String? place,
    bool selected,
    bool? unfolded,
  ) {
    final state = widget.state;
    final area = widget.area.id;
    final id = page?.id ?? table!.id;
    final parent =
        page?.parent ?? (table == null ? null : state.placement(table)?.parent);
    final expanded = unfolded == true;
    final drag = _RowDrag(
      page == null ? OpenPage.table(id) : OpenPage(area, id),
      page?.title ?? table!.name,
      area,
    );
    bool accepts(_RowDrag other) =>
        !other.favorite &&
        other.area == area &&
        other.id != id &&
        (other.kind != .page || !_within(other.id, page?.id ?? parent ?? ''));
    void open() {
      if (page != null) {
        state.open.value = drag.target;
      } else {
        state.openTable(drag.id);
      }
    }

    List<RowAction> additions() => [
      RowAction('Add a Page inside', () => _newPage(parent: id)),
      RowAction('Add a Table inside', () async {
        final made = await state.apply(
          mutation(.addDatabaseBlock, page: drag.id, text: ''),
        );
        if (made.block case final block?) {
          state.openNew(() => state.openTable(block));
        }
      }),
      RowAction('Add a Source inside…', () => _addSource(id)),
      if (SourcePlatform.separateFolders)
        RowAction(
          'Add a folder Source inside…',
          () => _addSource(id, folder: true),
        ),
    ];

    final rename = page == null
        ? null
        : () => unawaited(renamePage(context, state, page));
    final app = table?.app;
    final movable = app == null && table?.template == null;
    final actions = <RowAction?>[
      openInNewTab(context, open),
      state.favorites.action(drag.target),
      null,
      if (page case final page?) ...[
        ...additions(),
        RowAction('Rename…', rename!),
        RowAction('Duplicate', () => unawaited(state.duplicatePage(page.id))),
        RowAction(
          'Save as template',
          () => unawaited(state.templates.save(page.id)),
        ),
      ],
      if (table case final table?) ...[
        if (app == null)
          RowAction(
            'Rename…',
            () => unawaited(renameTable(context, state, table)),
          ),
        RowAction(
          'Copy link',
          () => unawaited(writeClipboard('$tableLink${table.id}')),
        ),
      ],
      if (movable) ..._moves(drag),
      null,
      if (app != null)
        RowAction(
          'Belongs to the App ${titled(state.apps.value.where((a) => a.id == app).firstOrNull?.name)}',
          _noAction,
          enabled: false,
        )
      else if (table case final table?)
        RowAction(
          'Move to Trash',
          () => unawaited(deleteTableAsked(context, state, table)),
          danger: true,
        )
      else
        RowAction(
          'Move to Trash',
          () => unawaited(deletePageAsked(context, state, drag.area, drag.id)),
          danger: true,
        ),
    ];
    return RowMenu(
      actions: actions,
      tools: [
        if (page != null)
          MenuButton<RowAction>(
            icon: LucideIcons.plus,
            tooltip: 'Add inside Page',
            entries: (choose) => menuEntries(additions(), choose),
            onSelected: (action) => action.onSelected(),
          ),
      ],
      builder: (context, menu, shown) {
        final row = _RowShell(
          selected: selected,
          onOpen: open,
          onRename: rename,
          depth: depth,
          expanded: unfolded,
          onToggle: () => _toggle(id),
          kind: page == null ? 'Table' : 'Page',
          place: place,
          title: drag.name,
          icon: PageIcon(
            page?.icon ?? table!.icon,
            fallback: page == null ? LucideIcons.table : LucideIcons.file,
          ),
          children: [
            _ToReview(
              of: drag.id,
              reviews: state.reviews,
              counts: (item) =>
                  (page == null ? item.tables : item.pages).contains(drag.id),
            ),
            Align(widthFactor: shown ? 1 : 0, child: menu),
          ],
        );
        if (!movable || place != null) return row;
        final move = Draggable<_RowDrag>(
          data: drag,
          feedback: _DragFeedback(name: titled(drag.name)),
          childWhenDragging: Opacity(opacity: 0.4, child: row),
          child: Stack(
            children: [
              row,
              Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                height: WsMetrics.space2,
                child: _DropTarget(
                  inside: false,
                  accepts: (other) => other.kind != .source && accepts(other),
                  onDropped: (other) => expanded
                      ? _move(other, parent: id, first: true)
                      : _move(
                          other,
                          parent: parent,
                          after: page?.id,
                          afterTable: table?.id,
                        ),
                  child: const SizedBox.expand(),
                ),
              ),
            ],
          ),
        );
        return page == null
            ? move
            : _DropTarget(
                inside: true,
                accepts: accepts,
                onDropped: (other) => _move(other, parent: id),
                child: move,
              );
      },
    );
  }
}

class const _Disclosure(
  final bool nests,
  final bool expanded,
  final VoidCallback toggle, {
  final bool source = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    width: 12 + WsMetrics.space2,
    child: nests
        ? InkButton(
            label: expanded ? 'Collapse' : 'Expand',
            key: Key(source ? 'source disclosure' : 'disclosure'),
            canRequestFocus: false,
            onTap: toggle,
            borderRadius: .circular(WsMetrics.radius),
            child: Align(
              alignment: .centerLeft,
              child: Icon(
                expanded ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                size: 11,
                color: context.ws.textFaint,
              ),
            ),
          )
        : null,
  );
}

class const _Label(final String title, final bool selected, final String? place)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Expanded(
    child: Column(
      mainAxisAlignment: .center,
      crossAxisAlignment: .start,
      children: [
        OneLine(title, _rowText(context, selected: selected)),
        if (place case final path?)
          OneLine(path, smallStyle(context.ws.textFaint)),
      ],
    ),
  );
}

class _RowNode() extends FocusNode {
  int depth = 0;
  bool selected = false;
}
