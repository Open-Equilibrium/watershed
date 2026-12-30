import 'package:flutter/material.dart';

import '../after_build.dart';
import '../choice_dialog.dart';
import '../menu.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef Choice<T> = ({T? item});

Future<Choice<T>?> chooseOne<T extends Object>(
  BuildContext context, {
  required Key dialogKey,
  required Key searchKey,
  required String search,
  required String none,
  required List<T> items,
  required String Function(T?) label,
  required Widget Function(T?) icon,
  required Key Function(T?) rowKey,
  bool withNew = false,
  String heading = 'Existing',
}) => showDialog<Choice<T>>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => _Chooser<T>(
    dialogKey: dialogKey,
    searchKey: searchKey,
    search: search,
    none: none,
    items: items,
    withNew: withNew,
    heading: heading,
    label: label,
    icon: icon,
    rowKey: rowKey,
  ),
);

class const _Chooser<T extends Object>({
  required final Key dialogKey,
  required final Key searchKey,
  required final String search,
  required final String none,
  required final List<T> items,
  required final bool withNew,
  required final String heading,
  required final String Function(T?) label,
  required final Widget Function(T?) icon,
  required final Key Function(T?) rowKey,
}) extends StatefulWidget {
  @override
  State<_Chooser<T>> createState() => _ChooserState<T>();
}

class _ChooserState<T extends Object>()
    extends State<_Chooser<T>>
    with FocusOnOpen {
  @override
  final initialFocus = FocusNode(debugLabel: 'Chooser search');
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final typed = _query.trim().toLowerCase();
    final found = [
      for (final item in widget.items)
        if (widget.label(item).toLowerCase().contains(typed)) item,
    ];
    final rows = <T?>[if (widget.withNew) null, ...found];
    final firstFound = widget.withNew ? 1 : 0;
    return choiceDialog(
      context,
      dialogKey: widget.dialogKey,
      empty: found.isNotEmpty
          ? null
          : widget.items.isEmpty
          ? widget.none
          : 'No results',
      choices: ChoiceList(
        count: rows.length,
        initial: typed.isEmpty || found.isEmpty ? 0 : firstFound,
        resetOn: _query,
        headings: {if (found.isNotEmpty) firstFound: widget.heading},
        header: choiceSearch(
          context,
          fieldKey: widget.searchKey,
          hint: widget.search,
          focus: initialFocus,
          onChanged: (text) => setState(() => _query = text),
        ),
        onChoose: (index) => Navigator.of(context).pop((item: rows[index])),
        itemBuilder: (context, index) => _Row(
          rowKey: widget.rowKey(rows[index]),
          label: widget.label(rows[index]),
          icon: widget.icon(rows[index]),
        ),
      ),
    );
  }
}

class const _Row({
  required final Key rowKey,
  required final String label,
  required final Widget icon,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MergeSemantics(
      child: Semantics(
        key: rowKey,
        label: label,
        button: true,
        child: Row(
          children: [
            icon,
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: .ellipsis,
                style: uiStyle(ws.text),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
