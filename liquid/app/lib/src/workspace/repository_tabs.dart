import 'package:flutter/material.dart';

import '../controls.dart';
import '../finishing.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
import 'choice_anchor.dart';
import 'list_place.dart';
import 'lookup.dart';
import 'tab_name.dart';
import 'table_query.dart';

class const RepositoryTabStrip({
  super.key,
  required final List<BridgeSourceTab> tabs,
  required final BridgeSourceTab? selected,
  required final Future<List<ViewCopies>> Function() copies,
  required final bool Function(BridgeSourceTab tab) drifted,
  required final ValueChanged<BridgeSourceTab> onSelect,
  required final ValueChanged<BridgeSourceTab> onKeep,
  required final VoidCallback onSaveCurrent,
  required final void Function(BridgeSourceTab tab, String name) onRename,
  required final ValueChanged<BridgeSourceTab>? onCopyLink,
  required final ValueChanged<BridgeSourceTab> onDelete,
  required final void Function(String moved, String? after) onMove,
  required final ValueChanged<BridgeSourceTab> onAddView,
  required final Finishing finishing,
}) extends StatefulWidget {
  @override
  State<RepositoryTabStrip> createState() => _RepositoryTabStripState();
}

class _RepositoryTabStripState()
    extends State<RepositoryTabStrip>
    with TabName<RepositoryTabStrip> {
  Future<List<ViewCopies>>? _copies;

  @override
  Finishing get finishing => widget.finishing;

  @override
  void rename(String id, String name) {
    final tab = widget.tabs.byId(id);
    if (tab != null && name != tab.name) widget.onRename(tab, name);
  }

  List<BridgeSourceTab> _missing(List<BridgeSourceTab> views) => [
    for (final view in views)
      if (widget.tabs.every((held) => held.name != view.name)) view,
  ];

  Widget _viewTab(WsPalette ws, int index, BridgeSourceTab tab) {
    final tabs = widget.tabs;
    final on = identical(tab, widget.selected);
    final editing = renaming == tab.id;
    final drifted = widget.drifted(tab);
    return QueryAnchor(
      key: ValueKey(tab.id),
      anchor: (toggle, open) {
        void activate() =>
            press(tab.id, on, () => widget.onSelect(tab), toggle);
        final shown = Container(
          alignment: .center,
          padding: const .symmetric(horizontal: WsMetrics.space3),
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
              ? nameEditor(
                  const Key('view name'),
                  tab.id,
                  tab.name,
                  TextStyle(color: ws.text),
                )
              : Text(
                  drifted ? '${tab.name} *' : tab.name,
                  style: TextStyle(
                    color: on ? ws.text : ws.textMuted,
                    fontWeight: on ? WsMetrics.fwMedium : null,
                  ),
                ),
        );
        return movable(
          tab.id,
          ids: () => [for (final tab in tabs) tab.id],
          onMove: widget.onMove,
          shown: shown,
          child: Semantics(
            label:
                '${tab.name}, View tab ${index + 1} of ${tabs.length}${on ? ', selected' : ''}${drifted ? ', changed' : ''}',
            button: true,
            selected: on,
            excludeSemantics: !editing,
            onTap: activate,
            child: MenuGesture(
              excludeFromSemantics: true,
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
        );
      },
      menu: (close) => queryMenu([
        if (drifted) ...[
          queryChoice(
            close,
            LucideIcons.check,
            'Update saved view',
            () => widget.onKeep(tab),
          ),
          queryChoice(
            close,
            LucideIcons.rotateCcw,
            'Discard changes',
            () => widget.onSelect(tab),
          ),
          const MenuDivider(),
        ],
        queryChoice(
          close,
          LucideIcons.pencil,
          'Rename',
          () => startRename(tab.id),
        ),
        if (widget.onCopyLink case final copy?)
          queryChoice(close, LucideIcons.link, 'Copy link', () => copy(tab)),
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
      padding: const .symmetric(horizontal: WsMetrics.space4),
      decoration: ruledBox(ws),
      child: ListView(
        scrollDirection: .horizontal,
        children: [
          for (final (index, tab) in widget.tabs.indexed)
            _viewTab(ws, index, tab),
          QueryAnchor(
            anchor: (toggle, open) => LiquidIconButton(
              key: const Key('view add'),
              icon: LucideIcons.plus,
              tooltip: 'Add a View tab',
              onPressed: () {
                _copies = open ? null : (widget.copies()..ignore());
                toggle();
              },
            ),
            menu: (close) => FutureBuilder(
              future: _copies,
              builder: (context, read) => queryMenu([
                queryChoice(
                  close,
                  LucideIcons.plus,
                  'Save current view…',
                  widget.onSaveCurrent,
                ),
                if (read.hasError)
                  const MenuHeading('Other views could not be read'),
                for (final (:from, :views) in read.data ?? const <ViewCopies>[])
                  if (_missing(views) case final views
                      when views.isNotEmpty) ...[
                    MenuHeading(from),
                    for (final view in views)
                      queryChoice(
                        close,
                        LucideIcons.listFilter,
                        view.name,
                        () => widget.onAddView(view),
                      ),
                  ],
              ]),
            ),
          ),
        ],
      ),
    );
  }
}
