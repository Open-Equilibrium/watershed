import 'package:flutter/material.dart';

import '../controls.dart';
import '../owns.dart';
import '../finishing.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
import 'choice_anchor.dart';
import 'lookup.dart';
import 'tab_name.dart';
import 'same_content.dart';
import 'table_query.dart';

const layouts = [
  (BridgeLayout.table, LucideIcons.table, 'Table'),
  (BridgeLayout.board, LucideIcons.kanban, 'Board'),
  (BridgeLayout.list, LucideIcons.list, 'List'),
  (BridgeLayout.calendar, LucideIcons.calendar, 'Calendar'),
];

IconData layoutIcon(BridgeLayout layout) =>
    layouts.firstWhere((shown) => shown.$1 == layout).$2;

String layoutName(BridgeLayout layout) =>
    layouts.firstWhere((shown) => shown.$1 == layout).$3;

BridgeTab tabOfLayout(BridgeLayout layout) => BridgeTab(
  id: '',
  name: layoutName(layout),
  layout: layout,
  week: false,
  sorts: const [],
  filters: const [],
  folded: const [],
  totals: const [],
);

BridgeTab copiedTab(
  BridgeTab tab, {
  String? name,
  BridgeLayout? layout,
  (String?,)? group,
  (String?,)? date,
  bool? week,
  BridgeGroupUnit? groupUnit,
  (List<String>?,)? cards,
  List<BridgeSort>? sorts,
  List<BridgeFilter>? filters,
  List<BridgeCell>? folded,
  List<BridgeFieldTotal>? totals,
  (String?,)? subGroup,
  List<BridgeCell>? subFolded,
  List<BridgeGroupLimit>? limits,
  List<BridgeEmptyGroups>? emptyGroups,
  List<BridgeHiddenGroup>? hidden,
}) => BridgeTab(
  id: tab.id,
  name: name ?? tab.name,
  layout: layout ?? tab.layout,
  group: group == null ? tab.group : group.$1,
  date: date == null ? tab.date : date.$1,
  week: week ?? tab.week,
  groupUnit: groupUnit ?? tab.groupUnit,
  cards: cards == null ? tab.cards : cards.$1,
  sorts: sorts ?? tab.sorts,
  filters: filters ?? tab.filters,
  folded: folded ?? tab.folded,
  totals: totals ?? tab.totals,
  subGroup: subGroup == null ? tab.subGroup : subGroup.$1,
  subFolded: subFolded ?? tab.subFolded,
  limits: limits ?? tab.limits,
  emptyGroups: emptyGroups ?? tab.emptyGroups,
  hidden: hidden ?? tab.hidden,
);

bool sameSetup(BridgeTab a, BridgeTab b) => sameContent(
  copiedTab(a, name: '', cards: (null,)),
  copiedTab(b, name: '', cards: (null,)),
);

class const TabStrip({
  super.key,
  required final List<BridgeTab> tabs,
  required final String active,
  required final ValueChanged<String> onSelect,
  required final ValueChanged<BridgeLayout> onAdd,
  required final void Function(String tab, String name) onRename,
  required final void Function(String tab, BridgeLayout layout) onLayout,
  required final ValueChanged<String> onDuplicate,
  required final ValueChanged<String> onDelete,
  required final void Function(String tab, String? after) onMove,
  required final Finishing finishing,
}) extends StatefulWidget {
  @override
  State<TabStrip> createState() => _TabStripState();
}

class _TabStripState() extends State<TabStrip> with TabName<TabStrip>, Owns {
  late final _add = own(FocusNode());

  @override
  Finishing get finishing => widget.finishing;

  @override
  void rename(String id, String name) {
    final tab = widget.tabs.byId(id);
    if (tab != null && name != tab.name) widget.onRename(id, name);
  }

  Widget _menu(BridgeTab tab, VoidCallback close) => queryMenu([
    queryChoice(close, LucideIcons.pencil, 'Rename', () => startRename(tab.id)),
    const MenuHeading('Layout'),
    for (final (layout, icon, name) in layouts)
      queryChoice(close, icon, name, () {
        if (tab.layout != layout) widget.onLayout(tab.id, layout);
      }, checked: tab.layout == layout),
    const MenuDivider(),
    queryChoice(
      close,
      LucideIcons.copy,
      'Duplicate tab',
      () => widget.onDuplicate(tab.id),
    ),
    if (widget.tabs.length > 1)
      queryChoice(
        close,
        LucideIcons.trash,
        'Delete tab',
        () => widget.onDelete(tab.id),
      ),
  ]);

  Widget _tab(BridgeTab tab) {
    final ws = context.ws;
    final on = tab.id == widget.active;
    final label = renaming == tab.id
        ? nameEditor(const Key('tab name'), tab.id, tab.name, uiStyle(ws.text))
        : Text(
            tab.name,
            style: uiStyle(
              on ? ws.text : ws.textMuted,
              on ? WsMetrics.fwMedium : null,
            ),
          );
    return QueryAnchor(
      anchor: (toggle, open) {
        final shown = Container(
          height: 32,
          padding: const .symmetric(horizontal: WsMetrics.space2),
          decoration: BoxDecoration(
            color: open ? ws.hover : null,
            border: Border(
              bottom: BorderSide(
                color: on ? ws.text : Colors.transparent,
                width: 2,
              ),
            ),
          ),
          child: Row(
            mainAxisSize: .min,
            children: [
              Icon(layoutIcon(tab.layout), size: 14, color: ws.textMuted),
              const SizedBox(width: WsMetrics.space2),
              label,
            ],
          ),
        );
        return movable(
          tab.id,
          ids: () => [for (final tab in widget.tabs) tab.id],
          onMove: widget.onMove,
          shown: shown,
          child: TapButton(
            key: Key('tab ${tab.id}'),
            selected: on,
            label: '${tab.name} tab',
            onTap: () =>
                press(tab.id, on, () => widget.onSelect(tab.id), toggle),
            onSecondaryTap: () {
              if (!on) widget.onSelect(tab.id);
              toggle();
            },
            child: shown,
          ),
        );
      },
      menu: (close) => _menu(tab, close),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 34,
      decoration: ruledBox(ws),
      alignment: .bottomLeft,
      child: SingleChildScrollView(
        scrollDirection: .horizontal,
        child: Row(
          crossAxisAlignment: .end,
          children: [
            for (final tab in widget.tabs) _tab(tab),
            QueryAnchor(
              key: const ValueKey('new tab anchor'),
              anchor: (toggle, open) => TapButton(
                key: const Key('add tab'),
                focusNode: _add,
                label: 'New tab',
                onTap: toggle,
                child: Container(
                  height: 32,
                  padding: const .symmetric(horizontal: WsMetrics.space2),
                  color: open ? ws.hover : null,
                  child: Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
                ),
              ),
              menu: (close) => queryMenu([
                const MenuHeading('New tab'),
                for (final (layout, icon, name) in layouts)
                  queryChoice(close, icon, name, () {
                    _add.requestFocus();
                    widget.onAdd(layout);
                  }),
              ]),
            ),
          ],
        ),
      ),
    );
  }
}
