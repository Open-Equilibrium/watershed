import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _listHeight = 288.0;
const _searchHeight = 48.0;

class FontMenu extends StatefulWidget {
  const FontMenu({
    super.key,
    required this.title,
    required this.families,
    required this.value,
    required this.standard,
    required this.onChanged,
  });

  final String title;
  final List<String> families;
  final String value;
  final String standard;
  final ValueChanged<String> onChanged;

  @override
  State<FontMenu> createState() => _FontMenuState();
}

class _FontMenuState extends State<FontMenu> {
  final _menu = OverlayPortalController();

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _menu,
    end: true,
    width: WsMetrics.widthMenu,
    height: _searchHeight + _listHeight,
    onTapOutside: (_) => _menu.hide(),
    menu: (_) => _FontList(
      families: widget.families,
      value: widget.value,
      standard: widget.standard,
      onLeave: _menu.hide,
      onChosen: (family) {
        _menu.hide();
        widget.onChanged(family);
      },
    ),
    child: SecondaryButton(
      label: widget.value.isEmpty ? widget.standard : widget.value,
      semanticsLabel:
          '${widget.title}: '
          '${widget.value.isEmpty ? widget.standard : widget.value}',
      onPressed: _menu.toggle,
    ),
  );
}

class _FontList extends StatefulWidget {
  const _FontList({
    required this.families,
    required this.value,
    required this.standard,
    required this.onLeave,
    required this.onChosen,
  });

  final List<String> families;
  final String value;
  final String standard;
  final VoidCallback onLeave;
  final ValueChanged<String> onChosen;

  @override
  State<_FontList> createState() => _FontListState();
}

class _FontListState extends State<_FontList> {
  static const _row = WsMetrics.rowMenu;

  final _query = TextEditingController();
  late final _focus = FocusNode(
    debugLabel: 'Font search',
    onKeyEvent: (_, event) => _picker.key(event),
  );
  late List<String> _found = _matching('');
  late int _chosen = math.max(0, _found.indexOf(widget.value));
  late final _scroll = ScrollController(
    initialScrollOffset: _centred(_chosen, _found.length),
  );

  static double _centred(int index, int count) =>
      (index * _row - (_listHeight - _row) / 2).clamp(
        0,
        math.max(0, count * _row - _listHeight),
      );

  List<String> _matching(String typed) => [
    if (widget.standard.toLowerCase().contains(typed) ||
        'default'.contains(typed))
      '',
    for (final family in widget.families)
      if (family.toLowerCase().contains(typed)) family,
  ];

  Picker get _picker => Picker(
    count: _found.length,
    chosen: _chosen,
    field: _query,
    onChoose: _mark,
    onTake: (index) => widget.onChosen(_found[index]),
    onEscape: widget.onLeave,
  );

  void _mark(int index) {
    setState(() => _chosen = index);
    final top = index * _row;
    final room = _scroll.position;
    if (top < room.pixels) {
      _scroll.jumpTo(top);
    } else if (top + _row > room.pixels + room.viewportDimension) {
      _scroll.jumpTo(top + _row - room.viewportDimension);
    }
  }

  void _search(String text) {
    setState(() {
      _found = _matching(text.trim().toLowerCase());
      _chosen = 0;
    });
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  @override
  void dispose() {
    _query.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return FloatingPanel(
      width: WsMetrics.widthMenu,
      padding: const EdgeInsets.all(WsMetrics.space2),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TextField(
            key: const Key('font search'),
            controller: _query,
            focusNode: _focus,
            autofocus: true,
            onChanged: _search,
            style: const TextStyle(fontSize: WsMetrics.fsCompact),
            decoration: const InputDecoration(
              isDense: true,
              hintText: 'Search fonts…',
            ),
          ),
          const SizedBox(height: WsMetrics.space2),
          if (_found.isEmpty)
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space3),
              child: Text('No fonts found.', style: smallStyle(ws.textFaint)),
            )
          else
            Flexible(
              child: SizedBox(
                height: math.min(_listHeight, _found.length * _row),
                child: ListView.builder(
                  controller: _scroll,
                  itemExtent: _row,
                  itemCount: _found.length,
                  itemBuilder: (context, index) => _family(ws, index),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _family(WsPalette ws, int index) {
    final family = _found[index];
    final standard = family.isEmpty;
    final held = family == widget.value;
    return MergeSemantics(
      child: Semantics(
        button: true,
        selected: held,
        child: MouseRegion(
          onEnter: (_) => setState(() => _chosen = index),
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => widget.onChosen(family),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: menuInset),
              decoration: index == _chosen
                  ? BoxDecoration(
                      color: ws.glassHighlight,
                      border: Border.all(color: ws.glassHighlightRim),
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
                    )
                  : null,
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  Expanded(
                    child: Text(
                      standard ? widget.standard : family,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: uiStyle(ws.text)
                          .copyWith(fontFamily: standard ? null : family),
                    ),
                  ),
                  if (standard)
                    Text('default', style: smallStyle(ws.textFaint)),
                  if (held)
                    Icon(
                      LucideIcons.check,
                      size: WsMetrics.iconMd,
                      color: ws.accent,
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
