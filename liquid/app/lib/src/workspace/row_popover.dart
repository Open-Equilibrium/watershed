import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../finishing.dart';
import '../rust/api/database.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_review.dart';
import 'cell_values.dart';
import 'joined_data.dart';
import 'lookup.dart';
import 'move_rows.dart';
import 'new_row_entry.dart';
import 'pending_values.dart';
import 'row_delete.dart';
import 'row_fields.dart';
import 'table_data.dart';
import 'table_view_parts.dart';
import 'unsaved_value.dart';
import 'workspace_state.dart';
import '../owns.dart';

class NewCard(
  final String place,
  final Map<String, BridgeCell> cells,
  final Future<String> Function() create,
) {
  late final row = PendingRow()
    ..cells.addAll(cells)
    ..id = create();
  final key = GlobalKey();
  bool initial = true;
  bool interrupted = false;
  bool used = false;
}

class const RowPopover({
  super.key,
  required final TableData data,
  required final BridgeRow? row,
  required final NewCard? adding,
  required final VoidCallback onClose,
  required final Object group,
}) extends StatefulWidget {
  static const width = 360.0;

  static double heightFor(int fields, {bool named = false}) =>
      (named ? 128 : 104) + 30.0 * fields;

  @override
  State<RowPopover> createState() => _RowPopoverState();
}

class _RowPopoverState() extends State<RowPopover> with Owns {
  late final _focus = own(FocusNode(debugLabel: 'Row popover'));
  String? _excerpt;
  final _titleKey = GlobalKey();
  BridgeCell? _before;

  @override
  void initState() {
    super.initState();
    final pending = _data.views.state.pendingValues;
    listen(pending, () {
      if (widget.row case final row?
          when pending.touched.contains((table: _data.block, row: row.id))) {
        setState(() {});
      }
    });
    if (widget.adding == null || _data.database.fields.title?.kind != .text) {
      afterBuild(_focus.requestFocus);
    }
    if (widget.row?.page ?? false) unawaited(_readExcerpt());
  }

  @override
  void didUpdateWidget(RowPopover old) {
    super.didUpdateWidget(old);
    if (widget.row?.page ?? false) unawaited(_readExcerpt());
  }

  TableData get _data =>
      widget.row == null ? widget.data : widget.data.of(widget.row!);

  Future<void> _readExcerpt() async {
    try {
      final read = await _data.read(
        query(.rowPage, block: _data.block, row: widget.row!.id),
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
    unawaited(widget.data.open(widget.row!, write: write));
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    widget.adding?.used = true;
    if (event.logicalKey == .escape) {
      widget.onClose();
      return .handled;
    }
    if (widget.row != null &&
        Keymap.of(context).pressed(event, .openRowInNewTab)) {
      _open();
      return .handled;
    }
    return .ignored;
  }

  Widget _pageLine() {
    final ws = context.ws;
    final written = widget.row!.page;
    return TapButton(
      key: const Key('row page line'),
      onTap: () => _open(write: !written),
      child: SizedBox(
        height: 30,
        child: Row(
          children: [
            Icon(LucideIcons.fileText, size: 14, color: ws.textFaint),
            const SizedBox(width: WsMetrics.space2),
            Expanded(
              child: OneLine(
                written ? _excerpt ?? '' : 'Type to write.',
                compactStyle(written ? ws.textMuted : ws.textFaint),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _title() {
    final (data, row, adding) = (_data, widget.row, widget.adding);
    final field = data.database.fields.title;
    final style = TextStyle(
      fontSize: WsMetrics.fsProse,
      fontWeight: WsMetrics.fwSemibold,
      color: context.ws.text,
    );
    if (field == null || field.kind != .text) {
      return OneLine(rowTitle(row!, data.database), style);
    }
    final state = data.views.state;
    final value = row == null
        ? adding!.row.cells[field.id]
        : data.shown(row, field.id);
    final before =
        row != null &&
            state.pendingValues.refusal(data.block, row.id, field.id) != null
        ? state.pendingValues.unread(data.block, row, field.id)?.from
        : value;
    final initial = adding?.initial ?? false;
    adding?.initial = false;
    final editor = BlurEdit(
      key: _titleKey,
      autofocus: initial,
      finishing: state.finishing,
      value: value?.text ?? '',
      save: (text) async {
        final from = _before ?? before ?? emptyValue;
        _before = null;
        Future<void> write(String id) async {
          if (field.found) {
            await data.typeFound(id, field.id, text, from: from);
          } else {
            await data.setCell(
              id,
              field.id,
              text.isEmpty ? emptyValue : textValue(.text, text),
              from: from,
              typed: text,
            );
          }
        }

        if (row == null) {
          state.pendingValues.send(
            UnsentText(data.block, text, from, target: adding!.row),
            adding.create,
            write,
          );
        } else {
          await write(row.id);
        }
        return true;
      },
      builder: (text, focus) => Focus(
        canRequestFocus: false,
        onKeyEvent: (_, event) {
          if (!text.value.composing.isCollapsed) return .skipRemainingHandlers;
          if (event is! KeyDownEvent ||
              event.logicalKey != .enter && event.logicalKey != .numpadEnter ||
              !SingleActivator(event.logicalKey)
                  .accepts(event, HardwareKeyboard.instance)) {
            return .ignored;
          }
          _focus.requestFocus();
          return .handled;
        },
        child: TextField(
          controller: text,
          focusNode: focus,
          style: style,
          decoration: const .collapsed(hintText: 'Untitled'),
          onChanged: (_) {
            adding?.used = true;
            _before ??= before ?? emptyValue;
          },
          onSubmitted: (_) => _focus.requestFocus(),
        ),
      ),
    );
    if (row == null) return editor;
    return unsavedMarked(
      state,
      data.block,
      row.id,
      field,
      reviewedCell(
        context,
        data.block,
        row.id,
        field.id,
        editor,
        kind: field.kind,
        value: value,
        fills: true,
      ),
      group: widget.group,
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
                  Expanded(child: _title()),
                  if (widget.row case final row?) ...[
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
                                row.id,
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
                            unawaited(deleteRow(page, _data, row));
                          },
                        ),
                      ],
                    ),
                  ],
                ],
              ),
              if (widget.row case final row?) ...[
                if (widget.data case final JoinedData joined)
                  SizedBox(
                    height: 24,
                    child: TableChip(joined.nameOf(row.table)),
                  ),
                const SizedBox(height: WsMetrics.space2),
                Flexible(
                  child: SingleChildScrollView(
                    child: RowFields(
                      data: _data,
                      row: row,
                      fields: _data.database.fields.title?.kind == .text
                          ? _data.database.fields.besideTitle
                          : _data.database.fields,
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
            ],
          ),
        ),
      ),
    );
  }
}
