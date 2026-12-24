import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../rust/api/database.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'joined_data.dart';
import 'move_rows.dart';
import 'new_row_entry.dart';
import 'row_delete.dart';
import 'row_fields.dart';
import 'table_data.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

class const RowPopover({
  super.key,
  required final TableData data,
  required final BridgeRow row,
  required final VoidCallback onClose,
  required final Object group,
}) extends StatefulWidget {
  static const width = 360.0;

  static double heightFor(int fields, {bool named = false}) =>
      (named ? 128 : 104) + 30.0 * fields;

  @override
  State<RowPopover> createState() => _RowPopoverState();
}

class _RowPopoverState() extends State<RowPopover> {
  final _focus = FocusNode(debugLabel: 'Row popover');
  String? _excerpt;

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
    if (widget.row.page) unawaited(_readExcerpt());
  }

  @override
  void didUpdateWidget(RowPopover old) {
    super.didUpdateWidget(old);
    if (widget.row.page) unawaited(_readExcerpt());
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  TableData get _data => widget.data.of(widget.row);

  Future<void> _readExcerpt() async {
    try {
      final read = await _data.read(
        query(.rowPage, block: _data.block, row: widget.row.id),
      );
      if (mounted && read.text != _excerpt) {
        setState(() => _excerpt = read.text);
      }
    } on Object {
      return;
    }
  }

  void _open({bool write = false}) {
    widget.onClose();
    unawaited(widget.data.open(widget.row, write: write));
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    if (event.logicalKey == .escape) {
      widget.onClose();
      return .handled;
    }
    if (Keymap.of(context).pressed(event, .openRowInNewTab)) {
      _open();
      return .handled;
    }
    return .ignored;
  }

  Widget _pageLine() {
    final ws = context.ws;
    final written = widget.row.page;
    return Semantics(
      button: true,
      child: GestureDetector(
        key: const Key('row page line'),
        behavior: .opaque,
        onTap: () => _open(write: !written),
        child: SizedBox(
          height: 30,
          child: Row(
            children: [
              Icon(LucideIcons.fileText, size: 14, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space2),
              Expanded(
                child: Text(
                  written ? _excerpt ?? '' : 'Type to write.',
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: compactStyle(written ? ws.textMuted : ws.textFaint),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Focus(
      focusNode: _focus,
      onKeyEvent: (_, event) => _key(event),
      child: FloatingPanel(
        key: const Key('row popover'),
        width: RowPopover.width,
        padding: const .all(WsMetrics.space3),
        child: Material(
          type: .transparency,
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      rowTitle(widget.row, _data.database),
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsProse,
                        fontWeight: WsMetrics.fwSemibold,
                        color: ws.text,
                      ),
                    ),
                  ),
                  LiquidIconButton(
                    key: const Key('open as page'),
                    icon: LucideIcons.maximize2,
                    tooltip: 'Open as Page',
                    onPressed: _open,
                  ),
                  MoreMenu(
                    key: const Key('row popover actions'),
                    plain: [
                      (
                        LucideIcons.arrowRightLeft,
                        'Move to…',
                        () {
                          final page = Navigator.of(context).context;
                          widget.onClose();
                          unawaited(
                            moveRows(page, _data.views.state, _data.block, [
                              widget.row.id,
                            ]),
                          );
                        },
                      ),
                    ],
                    items: [
                      (
                        LucideIcons.trash,
                        'Delete row',
                        () {
                          final page = Navigator.of(context).context;
                          widget.onClose();
                          unawaited(deleteRow(page, _data, widget.row));
                        },
                      ),
                    ],
                  ),
                ],
              ),
              if (widget.data case final JoinedData joined)
                SizedBox(
                  height: 24,
                  child: TableChip(joined.nameOf(widget.row.table)),
                ),
              const SizedBox(height: WsMetrics.space2),
              Flexible(
                child: SingleChildScrollView(
                  child: RowFields(
                    data: _data,
                    row: widget.row,
                    fields: _data.database.fields,
                    group: widget.group,
                    onSubmitted: _focus.requestFocus,
                  ),
                ),
              ),
              Container(
                height: 1,
                margin: const .symmetric(vertical: 6),
                color: ws.glassRim,
              ),
              _pageLine(),
            ],
          ),
        ),
      ),
    );
  }
}
