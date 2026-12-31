part of 'explorer.dart';

typedef _Favorite = ({OpenPage page, TabLabel label, String location});

class const _Favorites({
  required final WorkspaceState state,
  required final bool underRow,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => WhileShown(
    listenable: .merge([
      state.favorites,
      state.open,
      state.folded,
      state.rowPages,
      state.tables,
      for (final area in state.areas.value) ...[
        state.pages(area.id),
        state.sources(area.id),
      ],
    ]),
    builder: (context) {
      final rows = [for (final place in state.favorites.value) ?_shown(place)];
      if (rows.isEmpty) return const SliverToBoxAdapter();
      final folded = state.folded.value.contains('favorites');
      final heading = SidebarHeading(
        'Favorites',
        underRow: underRow,
        folded: folded,
        onToggle: () => state.toggleFold('favorites'),
      );
      return SliverMainAxisGroup(
        slivers: [
          SliverToBoxAdapter(child: _target(heading)),
          if (!folded)
            SliverList.list(
              children: [
                for (var i = 0; i < rows.length; i++) _row(context, rows, i),
              ],
            ),
        ],
      );
    },
  );

  _Favorite? _shown(PagePlace place) {
    final page = place.open;
    final table = state.tables.value.byId(
      page.table ?? state.rowPages[page.page]?.table,
    );
    final area = table?.area ?? page.area;
    final label = TabLabel.of(
      page.list == null ? place : PagePlace(.source(area, page.source!)),
      session: null,
      workspace: state,
    );
    if (label == null || state.areas.value.byId(area) == null) return null;
    final location = page.rowOf == null
        ? state.areaName(area)
        : titled(table?.name);
    return (page: page, label: label, location: location);
  }

  Widget _target(Widget child, [OpenPage? above]) => _DropTarget(
    inside: false,
    accepts: (drag) =>
        above == null || PagePlace(drag.target).id != PagePlace(above).id,
    onDropped: (drag) => state.favorites.put(drag.target, after: above),
    child: child,
  );

  Widget _row(BuildContext context, List<_Favorite> rows, int index) {
    final (:page, :label, :location) = rows[index];
    final id = PagePlace(page).id;
    final entry = state.pages(page.area).value.byId(page.page);
    void open() => state.favorites.click(
      () => page.table == null
          ? state.open.value = page
          : state.openTable(page.table!),
    );
    bool fits(int to) => to >= -1 && to < rows.length;
    void move(int to) {
      if (!fits(to)) return;
      state.favorites.put(page, after: to < 0 ? null : rows[to].page);
    }

    void up() => move(index - 2);
    void down() => move(index + 1);
    return CallbackShortcuts(
      key: ValueKey(id),
      bindings: Keymap.of(context)
          .bind({.moveBlockUp: up, .moveBlockDown: down}),
      child: _target(
        RowMenu(
          actions: [
            openInNewTab(context, open),
            RowAction('Move up', up, enabled: fits(index - 2)),
            RowAction('Move down', down, enabled: fits(index + 1)),
            state.favorites.action(page),
          ],
          builder: (context, menu, _) => Draggable<_RowDrag>(
            data: _RowDrag(page, label.title, page.area, favorite: true),
            feedback: _DragFeedback(name: label.title),
            child: _RowShell(
              title: label.title,
              icon: PageIcon(
                label.icon,
                fallback: page.list == null
                    ? label.glyph
                    : LucideIcons.folderGit,
              ),
              selected:
                  state.favorites.selected &&
                  PagePlace(state.open.value!).id == id,
              onOpen: open,
              onRename: entry == null
                  ? null
                  : () => unawaited(renamePage(context, state, entry)),
              children: [
                if (rows.where((row) => row.label.title == label.title).length >
                    1)
                  Flexible(
                    child: OneLine(
                      location,
                      compactStyle(context.ws.textFaint),
                    ),
                  ),
                menu,
              ],
            ),
          ),
        ),
        page,
      ),
    );
  }
}
