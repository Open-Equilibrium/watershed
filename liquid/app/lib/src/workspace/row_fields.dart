import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'field_panel.dart' show fieldKindIcon;
import 'link_menu.dart';
import 'lookup.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'workspace_state.dart';

class RowFields extends StatefulWidget {
  const RowFields({
    super.key,
    required this.data,
    required this.row,
    required this.fields,
    required this.group,
    this.onSubmitted,
    this.onPast,
  });

  final TableData data;
  final BridgeRow row;
  final List<BridgeField> fields;
  final Object group;
  final VoidCallback? onSubmitted;
  final VoidCallback? onPast;

  @override
  State<RowFields> createState() => _RowFieldsState();
}

class _RowFieldsState extends State<RowFields> {
  final _picks = <String, OverlayPortalController>{};
  final _nodes = <String, FocusNode>{};
  final _pickText = TextEditingController();
  final _texts = <String, TextEditingController>{};
  String? _typing;
  bool _closed = false;

  @override
  void dispose() {
    _closed = true;
    final typing = _data.database.fields.byId(_typing);
    if (typing != null) _typed(typing, _texts[typing.id]!.text);
    _pickText.dispose();
    for (final node in _nodes.values) {
      node.dispose();
    }
    for (final text in _texts.values) {
      text.dispose();
    }
    super.dispose();
  }

  TableData get _data => widget.data;

  FocusNode _nodeOf(String field) => _nodes.putIfAbsent(
    field,
    () => FocusNode(debugLabel: 'Row field $field'),
  );

  bool get _picking => _picks.values.any((pick) => pick.isShowing);

  BridgeCell? _held(BridgeField field) =>
      _data.cell(widget.row, field.id).value;

  void _write(BridgeField field, BridgeCell cell) {
    final (data, row) = (_data, widget.row);
    data
        .cell(row, field.id)
        .edit(
          (_) => cell.kind == BridgeCellKind.empty ? null : cell,
          (next) async => data.views.write(
            await data.typedCell(row.id, field, next ?? emptyValue),
            const [],
            shouldReport: unreported,
          ),
        )
        .then((_) => _changed(), onError: (Object _) => _refused(field.id));
    _changed();
  }

  void _changed() {
    if (mounted && !_closed) setState(() {});
  }

  void _refused(String field) {
    final text = !mounted || _typing == field ? null : _texts.remove(field);
    if (text != null) afterBuild(text.dispose);
    _changed();
  }

  void _typed(BridgeField field, String text) {
    final trimmed = text.trim();
    final held = _held(field);
    if (field.kind == BridgeFieldKind.number) {
      final number = trimmed.isEmpty ? null : _data.numbers.tryParse(trimmed);
      if (trimmed.isNotEmpty && number == null) return;
      if (number == null) {
        if (held != null) _write(field, emptyValue);
      } else if (held?.number != number) {
        _write(field, numberValue(number));
      }
      return;
    }
    if (trimmed == (held?.text ?? '')) return;
    _write(
      field,
      trimmed.isEmpty ? emptyValue : textValue(BridgeCellKind.text, trimmed),
    );
  }

  Future<void> _create(BridgeField field, String name) async {
    try {
      final added = await _data.write(
        _data.change(
          BridgeMutationKind.addOption,
          field: field.id,
          text: name,
          color: nextColor(field),
        ),
      );
      _write(field, textValue(BridgeCellKind.select, added.option!));
    } on Object {
      return;
    }
  }

  void _closePick() {
    for (final MapEntry(key: field, value: pick) in _picks.entries) {
      if (!pick.isShowing) continue;
      pick.hide();
      _nodeOf(field).requestFocus();
    }
  }

  void _pick(BridgeField field) {
    _closePick();
    final held = _held(field);
    final day = field.kind == BridgeFieldKind.date
        ? DateTime.tryParse(held?.text ?? '')
        : null;
    _pickText.text = day == null ? '' : _data.dayFormat.format(day);
    _picks[field.id]?.show();
  }

  KeyEventResult _key(BridgeField field, KeyEvent event) {
    if (event is KeyUpEvent || _picking) return KeyEventResult.ignored;
    final keys = HardwareKeyboard.instance;
    if (keys.isShiftPressed ||
        keys.isMetaPressed ||
        keys.isControlPressed ||
        keys.isAltPressed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter
          when event is KeyDownEvent:
        return _activate(field)
            ? KeyEventResult.handled
            : KeyEventResult.ignored;
      case LogicalKeyboardKey.arrowDown when widget.onPast != null:
        field.id == widget.fields.last.id
            ? widget.onPast!()
            : _nodeOf(field.id).nextFocus();
      case LogicalKeyboardKey.arrowUp when widget.onPast != null:
        _nodeOf(field.id).previousFocus();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  bool _activate(BridgeField field) {
    switch (field.kind) {
      case BridgeFieldKind.checkbox:
        _write(field, checkedValue(!(_held(field)?.checked ?? false)));
      case BridgeFieldKind.date ||
          BridgeFieldKind.select ||
          BridgeFieldKind.link:
        _pick(field);
      case BridgeFieldKind.button:
        final state = _data.views.state;
        if (heldByAgent(state, _data.block, widget.row, field)) return false;
        unawaited(state.press(_data.block, widget.row.id, field.id));
      case BridgeFieldKind.agent:
        openRowAgent(_data.views.state, _data.block, widget.row);
      case BridgeFieldKind.text ||
          BridgeFieldKind.number ||
          BridgeFieldKind.formula ||
          BridgeFieldKind.file:
        return false;
    }
    return true;
  }

  Widget _focusable(BridgeField field, Widget child) => Focus(
    focusNode: _nodeOf(field.id),
    onKeyEvent: (_, event) => _key(field, event),
    child: Builder(
      builder: (context) => DecoratedBox(
        decoration: roundedBox(
          Focus.of(context).hasPrimaryFocus ? context.ws.hover : null,
        ),
        child: child,
      ),
    ),
  );

  void _pickDay(BridgeField field, DateTime? day) {
    _write(
      field,
      day == null
          ? emptyValue
          : textValue(BridgeCellKind.date, storedDays.format(day)),
    );
    _closePick();
  }

  Widget _reviewed(BridgeField field, BridgeCell? held, Widget child) =>
      reviewedCell(
        context,
        _data.block,
        widget.row.id,
        field.id,
        child,
        kind: field.kind,
        value: held,
      );

  Widget _shown(BridgeField field, BridgeCell? held) {
    final empty = switch (field.kind) {
      BridgeFieldKind.checkbox || BridgeFieldKind.formula => false,
      BridgeFieldKind.link => held == null || held.links.isEmpty,
      _ => held == null,
    };
    return _reviewed(
      field,
      held,
      empty
          ? Text('Empty', style: compactStyle(context.ws.textFaint))
          : CellView(
              cell: held,
              kind: field.kind,
              options: _data.options,
              numbers: _data.numbers,
              days: _data.dayFormat,
              format: field.format,
              onLink: switch (field.link) {
                final table? => (row) => unawaited(
                  _data.views.state.openRow(table, row),
                ),
                null => null,
              },
            ),
    );
  }

  Widget _picked(
    BridgeField field,
    BridgeCell? held, {
    required double height,
    required Widget Function() menu,
  }) => AnchoredMenu(
    controller: _picks.putIfAbsent(field.id, OverlayPortalController.new),
    group: widget.group,
    height: height,
    onTapOutside: (_) => _closePick(),
    menu: (_) => menu(),
    child: GestureDetector(
      key: Key('pick ${field.id}'),
      behavior: HitTestBehavior.opaque,
      onTap: () => _pick(field),
      child: Align(alignment: Alignment.centerLeft, child: _shown(field, held)),
    ),
  );

  Widget _typedValue(BridgeField field, BridgeCell? held) {
    final ws = context.ws;
    final text = _texts.putIfAbsent(
      field.id,
      () => TextEditingController(
        text: field.kind == BridgeFieldKind.number
            ? (held == null ? '' : numberText(_data.numbers, held.number))
            : held?.text ?? '',
      ),
    );
    return Focus(
      onFocusChange: (focused) {
        _typing = focused ? field.id : null;
        if (!focused) _typed(field, text.text);
      },
      onKeyEvent: (_, event) => _key(field, event),
      child: _reviewed(
        field,
        held,
        TextField(
          focusNode: _nodeOf(field.id),
          controller: text,
          onSubmitted: (typed) {
            _typed(field, typed);
            widget.onSubmitted?.call();
          },
          textAlign: TextAlign.left,
          style: compactStyle(ws.text),
          decoration: InputDecoration.collapsed(
            hintText: 'Empty',
            hintStyle: TextStyle(color: ws.textFaint),
          ),
        ),
      ),
    );
  }

  Widget _value(BridgeField field) => switch (field.kind) {
    BridgeFieldKind.text || BridgeFieldKind.number => _editor(field),
    _ => _focusable(field, _editor(field)),
  };

  Widget _editor(BridgeField field) {
    final held = _held(field);
    final value = switch (field.kind) {
      BridgeFieldKind.text ||
      BridgeFieldKind.number => _typedValue(field, held),
      BridgeFieldKind.checkbox => GestureDetector(
        onTap: () => _write(field, checkedValue(!(held?.checked ?? false))),
        child: _shown(field, held),
      ),
      BridgeFieldKind.date => _picked(
        field,
        held,
        height: DatePicker.height,
        menu: () => DatePicker(
          text: _pickText,
          locale: _data.days,
          onDay: (day) => _pickDay(field, day),
          onEnter: () {
            final typed = _pickText.text.trim();
            final day = parseDay(typed, _data.days);
            day != null || (typed.isEmpty && held != null)
                ? _pickDay(field, day)
                : _closePick();
          },
          onClear: () => _pickDay(field, null),
          onClose: _closePick,
          onTab: (_) => _closePick(),
        ),
      ),
      BridgeFieldKind.select => _picked(
        field,
        held,
        height: SelectPicker.heightFor(field.options.length),
        menu: () => SelectPicker(
          field: field,
          text: _pickText,
          onPick: (option) {
            _write(field, textValue(BridgeCellKind.select, option.id));
            _closePick();
          },
          onCreate: (name) {
            unawaited(_create(field, name));
            _closePick();
          },
          onClose: _closePick,
          onTab: (_) => _closePick(),
        ),
      ),
      BridgeFieldKind.link => _picked(
        field,
        held,
        height: 320,
        menu: () => LinkMenu(
          key: ValueKey('link menu ${field.id}'),
          data: _data,
          field: field,
          row: widget.row,
          done: _closePick,
        ),
      ),
      BridgeFieldKind.button => RowButton(
        state: _data.views.state,
        table: _data.block,
        row: widget.row,
        field: field,
      ),
      BridgeFieldKind.agent => _reviewed(
        field,
        held,
        AgentCell(
          state: _data.views.state,
          table: _data.block,
          row: widget.row.id,
          title: rowTitle(widget.row, _data.database),
          worker: workerOn(widget.row),
          onRemove: () => _write(field, emptyValue),
          empty: Text(
            'Not assigned',
            style: compactStyle(context.ws.textFaint),
          ),
        ),
      ),
      BridgeFieldKind.formula || BridgeFieldKind.file => _shown(field, held),
    };
    return Align(alignment: Alignment.centerLeft, child: value);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final fields = Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final field in widget.fields)
          SizedBox(
            height: 30,
            child: Row(
              children: [
                SizedBox(
                  width: 120,
                  child: Row(
                    children: [
                      Icon(
                        fieldKindIcon(field.kind),
                        size: 14,
                        color: ws.textFaint,
                      ),
                      const SizedBox(width: WsMetrics.space2),
                      Flexible(
                        child: Text(
                          field.name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: compactStyle(ws.textMuted),
                        ),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: WsMetrics.space2),
                Expanded(
                  child: DefaultTextStyle.merge(
                    style: TextStyle(fontSize: WsMetrics.fsCompact),
                    child: _value(field),
                  ),
                ),
              ],
            ),
          ),
      ],
    );
    final added = reviewedRow(context, _data.block, widget.row.id);
    if (added == null) return fields;
    return Stack(
      clipBehavior: Clip.none,
      children: [
        fields,
        Positioned.fill(
          left: -WsMetrics.space2,
          right: -WsMetrics.space2,
          child: added,
        ),
      ],
    );
  }
}
