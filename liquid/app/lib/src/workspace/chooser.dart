import 'package:flutter/material.dart';

import '../menu.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'focus_gate.dart';

typedef Choice<T> = ({T? item, Object? request});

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
  Object? request,
  Object Function()? beginRequest,
}) => showDialog<Choice<T>>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => _Chooser<T>(
    request: request,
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
    beginRequest: beginRequest,
  ),
);

class _Chooser<T extends Object> extends StatefulWidget {
  const _Chooser({
    required this.dialogKey,
    required this.searchKey,
    required this.search,
    required this.none,
    required this.items,
    required this.withNew,
    required this.label,
    required this.icon,
    required this.rowKey,
    this.current,
    this.request,
    this.beginRequest,
  });

  final Key dialogKey;
  final Key searchKey;
  final String search;
  final String none;
  final List<T> items;
  final bool withNew;
  final String Function(T?) label;
  final Widget Function(T?) icon;
  final Key Function(T?) rowKey;
  final bool Function(T?)? current;
  final Object? request;
  final Object Function()? beginRequest;

  @override
  State<_Chooser<T>> createState() => _ChooserState<T>();
}

class _ChooserState<T extends Object> extends State<_Chooser<T>> {
  final _search = FocusNode(debugLabel: 'Chooser search');
  var _query = '';

  @override
  void initState() {
    super.initState();
    final request = widget.request;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(request, _search);
    });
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
          borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360),
          child: Padding(
            padding: const EdgeInsets.all(WsMetrics.space2),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    child: ChoiceList(
                      count: rows.length,
                      initial: typed.isEmpty || found.isEmpty ? 0 : firstFound,
                      resetOn: _query,
                      headings: {if (found.isNotEmpty) firstFound: 'Existing'},
                      header: Padding(
                        padding: const EdgeInsets.only(
                          bottom: WsMetrics.space2,
                        ),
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
                              borderRadius: BorderRadius.circular(
                                WsMetrics.radiusMd,
                              ),
                            ),
                          ),
                        ),
                      ),
                      onChoose: (index) => Navigator.of(context).pop((
                        item: rows[index],
                        request: widget.beginRequest?.call(),
                      )),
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
                    padding: const EdgeInsets.all(WsMetrics.space2),
                    child: Text(
                      widget.items.isEmpty ? widget.none : 'No results',
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textFaint,
                      ),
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

class _Row extends StatelessWidget {
  const _Row({
    required this.rowKey,
    required this.label,
    required this.icon,
    required this.current,
  });

  final Key rowKey;
  final String label;
  final Widget icon;
  final bool current;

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
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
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
