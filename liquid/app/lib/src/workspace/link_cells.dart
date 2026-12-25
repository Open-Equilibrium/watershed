import 'package:flutter/material.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'formula_text.dart';
import 'moved_rows.dart' show MovedLinks;
import 'row_page_mark.dart';

List<Suggestion> linkedSuggestions(BridgeDatabase database) => [
  for (final field in database.fields)
    Suggestion(
      '${database.name}.${field.name}',
      'Field',
      reference: Reference('{${field.id}}', '${database.name}.${field.name}'),
    ),
];

class const LinkChips({
  super.key,
  required final List<BridgeLinkedRow> links,
  final ValueChanged<String>? onOpen,
  final MovedLinks? moved,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: WsMetrics.space1,
      runSpacing: WsMetrics.space1,
      children: [
        for (final link in links) ...[
          _opened(
            link,
            Container(
              padding: const .symmetric(horizontal: WsMetrics.space2),
              decoration: roundedBox(ws.subtle),
              child: Row(
                mainAxisSize: .min,
                children: [
                  if (link.page) ...[
                    const RowPageMark(size: 12),
                    const SizedBox(width: WsMetrics.space1),
                  ],
                  Flexible(
                    child: Text.rich(
                      TextSpan(
                        children: [
                          if (link.shownId case final id?)
                            TextSpan(
                              text: '$id  ',
                              style: TextStyle(color: ws.textMuted),
                            ),
                          TextSpan(text: link.name),
                        ],
                      ),
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text),
                    ),
                  ),
                ],
              ),
            ),
          ),
          if ((link.moved, moved) case (final table?, final moved?))
            Tooltip(
              message:
                  'New links are picked from ${moved.from} only. Sums over '
                  'this field count ${moved.from} rows.',
              child: Text(
                'now in ${moved.named(table)}',
                style: smallStyle(ws.textMuted),
              ),
            ),
        ],
      ],
    );
  }

  Widget _opened(BridgeLinkedRow link, Widget chip) => switch (onOpen) {
    final open? => Semantics(
      link: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          key: ValueKey('linked ${link.id}'),
          onTap: () => open(link.id),
          child: chip,
        ),
      ),
    ),
    null => chip,
  };
}

typedef LinkChoice = ({String id, String name, String? shownId});

class const LinkPicker({
  super.key,
  required final String heading,
  required final List<LinkChoice> choices,
  required final Set<String> chosen,
  required final ValueChanged<String> onChoose,
  required final VoidCallback onClose,
  final ValueChanged<String>? onSearch,
  final VoidCallback? onChangeTable,
  final Map<String, String> notes = const {},
  final VoidCallback? onClear,
}) extends StatefulWidget {
  @override
  State<LinkPicker> createState() => _LinkPickerState();
}

class _LinkPickerState() extends State<LinkPicker> {
  final _search = TextEditingController();
  late final _focus = FocusNode(
    debugLabel: 'Link choices',
    onKeyEvent: (_, event) => _picker.key(event),
  );
  var _at = 0;

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _search.dispose();
    _focus.dispose();
    super.dispose();
  }

  VoidCallback? get _last => widget.onClear ?? widget.onChangeTable;

  Picker get _picker {
    final choices = widget.choices;
    final last = _last;
    return Picker(
      count: choices.length + (last == null ? 0 : 1),
      chosen: _at,
      onChoose: (index) => setState(() => _at = index),
      onTake: (index) => index < choices.length
          ? widget.onChoose(choices[index].id)
          : last?.call(),
      onEscape: widget.onClose,
      field: _search,
      width: 280,
      before: {
        if (choices.isEmpty)
          0: MenuHeading(_search.text.isEmpty ? 'No rows yet' : 'No row found')
        else if (last != null)
          choices.length: const MenuDivider(),
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final choices = widget.choices;
    final menu = _picker.menu(
      framed: true,
      (index, take) => index < choices.length
          ? MenuRow(
              key: ValueKey('link choice ${choices[index].id}'),
              lead: choices[index].shownId,
              label: choices[index].name,
              detail: widget.notes[choices[index].id],
              checked: widget.chosen.contains(choices[index].id),
              onTap: take,
            )
          : widget.onClear == null
          ? MenuRow(
              icon: LucideIcons.arrowLeftRight,
              label: 'Change table…',
              onTap: take,
            )
          : MenuRow(label: 'Clear', onTap: take),
      top: [
        if (widget.onSearch case final search?)
          MenuWidget(
            Container(
              height: WsMetrics.rowMenu,
              margin: const .all(WsMetrics.space1),
              padding: const .symmetric(horizontal: WsMetrics.space3),
              alignment: .centerLeft,
              decoration: roundedBox(
                ws.card,
                border: ws.focus,
                width: WsMetrics.focusWidth,
              ),
              child: TextField(
                key: const Key('link search'),
                controller: _search,
                focusNode: _focus,
                style: uiStyle(ws.text),
                onChanged: (text) {
                  setState(() => _at = 0);
                  search(text);
                },
                decoration: .collapsed(
                  hintText: 'Find a row',
                  hintStyle: TextStyle(color: ws.textFaint),
                ),
              ),
            ),
          ),
        MenuHeading(widget.heading),
      ],
    );
    return widget.onSearch == null
        ? Focus(focusNode: _focus, child: menu)
        : menu;
  }
}
