import 'package:flutter/material.dart';

import '../agent/issue_views.dart';
import '../controls.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
import 'tab_name.dart';
import 'table_query.dart';

class RepositoryTabStrip extends StatefulWidget {
  const RepositoryTabStrip({
    super.key,
    required this.tabs,
    required this.selected,
    required this.savedViews,
    required this.onSelect,
    required this.onRename,
    required this.onCopyLink,
    required this.onDelete,
    required this.onMove,
    required this.onAddView,
  });

  final List<BridgeSourceTab> tabs;
  final BridgeSourceTab? selected;
  final List<IssueView> savedViews;
  final ValueChanged<BridgeSourceTab> onSelect;
  final void Function(BridgeSourceTab tab, String name) onRename;
  final ValueChanged<BridgeSourceTab> onCopyLink;
  final ValueChanged<BridgeSourceTab> onDelete;
  final void Function(BridgeSourceTab moved, BridgeSourceTab onto) onMove;
  final ValueChanged<IssueView> onAddView;

  @override
  State<RepositoryTabStrip> createState() => _RepositoryTabStripState();
}

class _RepositoryTabStripState extends State<RepositoryTabStrip>
    with TabName<RepositoryTabStrip> {
  @override
  String get focusLabel => 'View tab name';

  @override
  void rename(String id, String name) {
    final tab = widget.tabs.where((shown) => shown.id == id).firstOrNull;
    if (tab != null && name != tab.name) widget.onRename(tab, name);
  }

  Widget _viewTab(WsPalette ws, int index, BridgeSourceTab tab) {
    final tabs = widget.tabs;
    final on = identical(tab, widget.selected);
    final editing = renaming == tab.id;
    return QueryAnchor(
      anchor: (toggle, open) {
        void activate() {
          if (editing) return;
          if (on) {
            toggle();
          } else {
            widget.onSelect(tab);
          }
        }

        final shown = Container(
          alignment: Alignment.center,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          decoration: BoxDecoration(
            color: open ? ws.hover : null,
            border: Border(
              bottom: BorderSide(
                width: 2,
                color: on ? ws.accent : Colors.transparent,
              ),
            ),
          ),
          child: editing
              ? nameEditor(const Key('view name'), TextStyle(color: ws.text))
              : Text(
                  tab.name,
                  style: TextStyle(
                    color: on ? ws.text : ws.textMuted,
                    fontWeight: on ? WsMetrics.fwMedium : null,
                  ),
                ),
        );
        return DragTarget<BridgeSourceTab>(
          onAcceptWithDetails: (dropped) => widget.onMove(dropped.data, tab),
          builder: (context, _, _) => Draggable<BridgeSourceTab>(
            data: tab,
            axis: Axis.horizontal,
            feedback: Material(color: Colors.transparent, child: shown),
            childWhenDragging: Opacity(opacity: 0.4, child: shown),
            child: Semantics(
              label:
                  '${tab.name}, View tab ${index + 1} of ${tabs.length}${on ? ', selected' : ''}',
              button: true,
              selected: on,
              excludeSemantics: !editing,
              onTap: activate,
              child: GestureDetector(
                onSecondaryTap: () {
                  if (!on) widget.onSelect(tab);
                  toggle();
                },
                child: InkWell(
                  key: Key('view ${tab.id}'),
                  onTap: activate,
                  child: shown,
                ),
              ),
            ),
          ),
        );
      },
      menu: (close) => queryMenu([
        queryChoice(
          close,
          LucideIcons.pencil,
          'Rename',
          () => startRename(tab.id, tab.name),
        ),
        queryChoice(
          close,
          LucideIcons.link,
          'Copy link',
          () => widget.onCopyLink(tab),
        ),
        if (tabs.length > 1) ...[
          const MenuDivider(),
          queryChoice(
            close,
            LucideIcons.trash,
            'Delete tab',
            () => widget.onDelete(tab),
          ),
        ],
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 34,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: ListView(
        scrollDirection: Axis.horizontal,
        children: [
          for (final (index, tab) in widget.tabs.indexed)
            _viewTab(ws, index, tab),
          if (widget.savedViews.isNotEmpty)
            QueryAnchor(
              anchor: (toggle, open) => LiquidIconButton(
                key: const Key('view add'),
                icon: LucideIcons.plus,
                tooltip: 'Add a View tab',
                onPressed: toggle,
              ),
              menu: (close) => queryMenu([
                const MenuHeading('Saved on this device'),
                for (final view in widget.savedViews)
                  queryChoice(
                    close,
                    LucideIcons.listFilter,
                    view.name,
                    () => widget.onAddView(view),
                  ),
              ]),
            ),
        ],
      ),
    );
  }
}
