import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'joined_data.dart';
import 'lookup.dart';

const addable = {
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.select,
  BridgeFieldKind.date,
  BridgeFieldKind.checkbox,
  BridgeFieldKind.file,
};

class JoinedColumnMenu extends StatefulWidget {
  const JoinedColumnMenu({
    super.key,
    required this.field,
    required this.name,
    required this.fixed,
    required this.named,
    required this.onClose,
    required this.onSort,
    required this.onFields,
    required this.onHide,
    required this.onOwnName,
  });

  final BridgeField field;
  final TextEditingController name;
  final bool fixed;
  final bool named;
  final void Function({bool drop}) onClose;
  final ValueChanged<bool> onSort;
  final VoidCallback onFields;
  final VoidCallback onHide;
  final VoidCallback onOwnName;

  @override
  State<JoinedColumnMenu> createState() => _JoinedColumnMenuState();
}

class _JoinedColumnMenuState extends State<JoinedColumnMenu> {
  late final _focus = FocusNode(debugLabel: 'Column menu', onKeyEvent: _key);

  bool get _builtIn => widget.field.id == tableColumn;

  @override
  void initState() {
    super.initState();
    if (!_builtIn) afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent || !widget.name.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        widget.onClose();
      case LogicalKeyboardKey.escape:
        widget.onClose(drop: true);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Menu(
      key: const Key('field menu'),
      width: 250,
      keys: _builtIn,
      entries: [
        if (!_builtIn) ...[
          MenuWidget(
            Container(
              height: WsMetrics.rowMenu,
              margin: const EdgeInsets.all(WsMetrics.space1),
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              alignment: Alignment.centerLeft,
              decoration: roundedBox(
                ws.card,
                border: ws.focus,
                width: WsMetrics.focusWidth,
              ),
              child: TextField(
                controller: widget.name,
                focusNode: _focus,
                selectAllOnFocus: false,
                style: uiStyle(ws.text),
                decoration: const InputDecoration.collapsed(hintText: null),
              ),
            ),
          ),
          MenuWidget(
            Padding(
              padding: const EdgeInsets.fromLTRB(
                WsMetrics.space3,
                0,
                WsMetrics.space3,
                WsMetrics.space2,
              ),
              child: Text(
                'The name in this View. Everyone who can open the Page sees '
                'it.',
                style: smallStyle(ws.textMuted),
              ),
            ),
          ),
          if (widget.named)
            MenuRow(
              icon: LucideIcons.undo2,
              label: 'Use the name in the Table',
              onTap: widget.onOwnName,
            ),
          const MenuDivider(),
        ],
        MenuRow(
          icon: LucideIcons.arrowUp,
          label: 'Sort ascending',
          onTap: () => widget.onSort(false),
        ),
        MenuRow(
          icon: LucideIcons.arrowDown,
          label: 'Sort descending',
          onTap: () => widget.onSort(true),
        ),
        if (!_builtIn) ...[
          const MenuDivider(),
          MenuRow(
            icon: LucideIcons.layoutList,
            label: 'Fields and values…',
            onTap: widget.onFields,
          ),
          if (!widget.fixed)
            MenuRow(
              icon: LucideIcons.eyeOff,
              label: 'Hide in this View',
              onTap: widget.onHide,
            ),
        ],
      ],
    );
  }
}

class MissingFieldMenu extends StatelessWidget {
  const MissingFieldMenu({
    super.key,
    required this.data,
    required this.table,
    required this.column,
    required this.onClose,
    required this.onChoose,
  });

  static const width = 326.0;

  final JoinedData data;
  final String table;
  final BridgeField column;
  final VoidCallback onClose;
  final VoidCallback onChoose;

  void _add() {
    onClose();
    unawaited(data.addField(table, column).then((_) {}, onError: (_) {}));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final owner = data.nameOf(table);
    final name = titled(column.name);
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
      child: Menu(
        key: const Key('missing field'),
        width: MissingFieldMenu.width,
        entries: [
          MenuWidget(
            Padding(
              padding: const EdgeInsets.fromLTRB(
                WsMetrics.space3,
                WsMetrics.space2,
                WsMetrics.space3,
                WsMetrics.space3,
              ),
              child: Text(
                '$owner has no field “$name”.',
                style: compactStyle(ws.text),
              ),
            ),
          ),
          if (addable.contains(column.kind))
            MenuRow(
              icon: LucideIcons.plus,
              label: 'Add “$name” to $owner',
              onTap: _add,
            ),
          MenuRow(
            icon: LucideIcons.layoutList,
            label: 'Choose a field of $owner…',
            onTap: onChoose,
          ),
        ],
      ),
    );
  }
}
