import 'package:flutter/material.dart';

import '../after_build.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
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
  bool Function(T?)? current,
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
    label: label,
    icon: icon,
    rowKey: rowKey,
    current: current,
  ),
);

class const _Chooser<T extends Object>({
  required final Key dialogKey,
  required final Key searchKey,
  required final String search,
  required final String none,
  required final List<T> items,
  required final bool withNew,
  required final String Function(T?) label,
  required final Widget Function(T?) icon,
  required final Key Function(T?) rowKey,
  final bool Function(T?)? current,
}) extends StatefulWidget {
  @override
  State<_Chooser<T>> createState() => _ChooserState<T>();
}

class _ChooserState<T extends Object>() extends State<_Chooser<T>> {
  final _search = FocusNode(debugLabel: 'Chooser search');
  var _query = '';

  @override
  void initState() {
    super.initState();
    afterBuild(_search.requestFocus);
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final typed = _query.trim().toLowerCase();
    final found = [
      for (final item in widget.items)
        if (widget.label(item).toLowerCase().contains(typed)) item,
    ];
    final rows = <T?>[if (widget.withNew) null, ...found];
    final firstFound = widget.withNew ? 1 : 0;
    return CallbackShortcuts(
      bindings: {escapeKey: () => Navigator.of(context).pop()},
      child: Dialog(
        key: widget.dialogKey,
        backgroundColor: ws.surface,
        shape: RoundedRectangleBorder(
          borderRadius: .circular(WsMetrics.radius),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360),
          child: Padding(
            padding: const .all(WsMetrics.space2),
            child: Column(
              mainAxisSize: .min,
              crossAxisAlignment: .stretch,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    child: ChoiceList(
                      count: rows.length,
                      initial: typed.isEmpty || found.isEmpty ? 0 : firstFound,
                      resetOn: _query,
                      headings: {if (found.isNotEmpty) firstFound: 'Existing'},
                      header: Padding(
                        padding: const .only(bottom: WsMetrics.space2),
                        child: TextField(
                          key: widget.searchKey,
                          focusNode: _search,
                          onChanged: (text) => setState(() => _query = text),
                          style: const TextStyle(fontSize: WsMetrics.fsCompact),
                          decoration: InputDecoration(
                            isDense: true,
                            hintText: widget.search,
                            prefixIcon: Icon(
                              LucideIcons.search,
                              size: WsMetrics.iconSm,
                              color: ws.textFaint,
                            ),
                            prefixIconConstraints: const BoxConstraints(
                              minWidth: 28,
                            ),
                            border: OutlineInputBorder(
                              borderRadius: .circular(WsMetrics.radius),
                            ),
                          ),
                        ),
                      ),
                      onChoose: (index) =>
                          Navigator.of(context).pop((item: rows[index])),
                      itemBuilder: (context, index, _) => _Row(
                        rowKey: widget.rowKey(rows[index]),
                        label: widget.label(rows[index]),
                        icon: widget.icon(rows[index]),
                        current: widget.current?.call(rows[index]) ?? false,
                      ),
                    ),
                  ),
                ),
                if (found.isEmpty)
                  Padding(
                    padding: const .all(WsMetrics.space2),
                    child: Text(
                      widget.items.isEmpty ? widget.none : 'No results',
                      style: smallStyle(ws.textFaint),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class const _Row({
  required final Key rowKey,
  required final String label,
  required final Widget icon,
  required final bool current,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MergeSemantics(
      child: Semantics(
        key: rowKey,
        label: label,
        button: true,
        selected: current,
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
            if (current)
              Icon(
                LucideIcons.check,
                size: WsMetrics.iconSm,
                color: ws.textMuted,
              ),
          ],
        ),
      ),
    );
  }
}
