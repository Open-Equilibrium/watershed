import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/issue_views.dart';
import '../controls.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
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

class _RepositoryTabStripState extends State<RepositoryTabStrip> {
  String? _renaming;
  final _name = TextEditingController();
  final _nameFocus = FocusNode(debugLabel: 'View tab name');

  @override
  void initState() {
    super.initState();
    _nameFocus.addListener(() {
      if (!_nameFocus.hasFocus) _finishRename();
    });
  }

  @override
  void dispose() {
    _name.dispose();
    _nameFocus.dispose();
    super.dispose();
  }

  void _startRename(BridgeSourceTab tab) {
    setState(() => _renaming = tab.id);
    _name.value = TextEditingValue(
      text: tab.name,
      selection: TextSelection(baseOffset: 0, extentOffset: tab.name.length),
    );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _nameFocus.requestFocus();
    });
  }

  void _finishRename({bool keep = true}) {
    final id = _renaming;
    if (id == null) return;
    setState(() => _renaming = null);
    final name = _name.text.trim();
    final tab = widget.tabs.where((shown) => shown.id == id).firstOrNull;
    if (!keep || name.isEmpty || tab == null || name == tab.name) return;
    widget.onRename(tab, name);
  }

  Widget _viewTab(WsPalette ws, int index, BridgeSourceTab tab) {
    final tabs = widget.tabs;
    final on = identical(tab, widget.selected);
    final renaming = _renaming == tab.id;
    return QueryAnchor(
      anchor: (toggle, open) {
        void activate() {
          if (renaming) return;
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
          child: renaming
              ? SizedBox(
                  width: 120,
                  child: CallbackShortcuts(
                    bindings: {
                      const SingleActivator(LogicalKeyboardKey.escape): () =>
                          _finishRename(keep: false),
                    },
                    child: TextField(
                      key: const Key('view name'),
                      controller: _name,
                      focusNode: _nameFocus,
                      onSubmitted: (_) => _finishRename(),
                      style: TextStyle(color: ws.text),
                      decoration: const InputDecoration.collapsed(hintText: ''),
                    ),
                  ),
                )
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
              excludeSemantics: !renaming,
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
      menu: (close) => ChoiceMenu(
        onClose: close,
        sections: [
          (
            label: null,
            choices: [
              (
                icon: LucideIcons.pencil,
                label: 'Rename',
                checked: false,
                onTap: () => _startRename(tab),
              ),
              (
                icon: LucideIcons.link,
                label: 'Copy link',
                checked: false,
                onTap: () => widget.onCopyLink(tab),
              ),
            ],
          ),
          if (tabs.length > 1)
            (
              label: null,
              choices: [
                (
                  icon: LucideIcons.trash,
                  label: 'Delete tab',
                  checked: false,
                  onTap: () => widget.onDelete(tab),
                ),
              ],
            ),
        ],
      ),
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
              menu: (close) => ChoiceMenu(
                onClose: close,
                sections: [
                  (
                    label: 'Saved on this device',
                    choices: [
                      for (final view in widget.savedViews)
                        (
                          icon: LucideIcons.listFilter,
                          label: view.name,
                          checked: false,
                          onTap: () => widget.onAddView(view),
                        ),
                    ],
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
