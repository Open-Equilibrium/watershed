import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'joined_data.dart';
import 'lookup.dart';

const addable = {
  FieldKind.text,
  FieldKind.number,
  FieldKind.select,
  FieldKind.date,
  FieldKind.checkbox,
  FieldKind.file,
};

class const JoinedColumnMenu({
  super.key,
  required final BridgeField field,
  required final TextEditingController name,
  required final bool fixed,
  required final bool named,
  required final void Function({bool drop}) onClose,
  required final ValueChanged<bool> onSort,
  required final VoidCallback onFields,
  required final VoidCallback onHide,
  required final VoidCallback onSelect,
  required final VoidCallback onOwnName,
}) extends StatefulWidget {
  @override
  State<JoinedColumnMenu> createState() => _JoinedColumnMenuState();
}

class _JoinedColumnMenuState() extends State<JoinedColumnMenu> {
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
      return .ignored;
    }
    switch (event.logicalKey) {
      case .enter || .numpadEnter:
        widget.onClose();
      case .escape:
        widget.onClose(drop: true);
      default:
        return .ignored;
    }
    return .handled;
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
              margin: const .all(WsMetrics.space1),
              padding: const .symmetric(horizontal: WsMetrics.space3),
              alignment: .centerLeft,
              decoration: roundedBox(
                ws.card,
                border: ws.focus,
                width: WsMetrics.focusWidth,
              ),
              child: Semantics(
                label: 'Name',
                child: TextField(
                  controller: widget.name,
                  focusNode: _focus,
                  selectAllOnFocus: false,
                  style: uiStyle(ws.text),
                  decoration: const .collapsed(hintText: null),
                ),
              ),
            ),
          ),
          MenuWidget(
            Padding(
              padding: const .fromLTRB(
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
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.columns3,
          label: 'Select column',
          onTap: widget.onSelect,
        ),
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
    );
  }
}

class const MissingFieldMenu({
  super.key,
  required final JoinedData data,
  required final String table,
  required final BridgeField column,
  required final VoidCallback onClose,
  required final VoidCallback onChoose,
}) extends StatelessWidget {
  static const width = 326.0;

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
      bindings: {const SingleActivator(.escape): onClose},
      child: Menu(
        key: const Key('missing field'),
        width: MissingFieldMenu.width,
        entries: [
          MenuWidget(
            Padding(
              padding: const .fromLTRB(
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
