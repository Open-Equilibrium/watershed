import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import 'address_view.dart';
import 'ai_value.dart';
import 'cell_face.dart';
import 'cell_values.dart';
import 'field_panel.dart' show ShownField;
import 'field_rules.dart';
import 'lookup.dart';
import 'same_content.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'value_picker.dart';
import 'workspace_state.dart';

class const RowFields({
  super.key,
  required final TableData data,
  required final BridgeRow row,
  required final List<BridgeField> fields,
  required final Object group,
  final VoidCallback? onSubmitted,
  final VoidCallback? onPast,
}) extends StatefulWidget {
  @override
  State<RowFields> createState() => _RowFieldsState();
}

class _RowFieldsState() extends State<RowFields> with Owns {
  final _picks = <String, OverlayPortalController>{};
  final _nodes = <String, FocusNode>{};
  late final _pickText = own(TextEditingController());
  final _texts = <String, TextEditingController>{};
  String? _typing;
  bool _closed = false;

  @override
  void dispose() {
    _closed = true;
    final typing = _data.database.fields.byId(_typing);
    if (typing != null) _typed(typing, _texts[typing.id]!.text);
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
    _save(
      field,
      cell,
      (next) => data.views.write(
        data.change(
          .setCell,
          row: row.id,
          field: field.id,
          cell: next ?? emptyValue,
        ),
        const [],
        shouldReport: unreported,
      ),
    );
  }

  void _save(
    BridgeField field,
    BridgeCell cell,
    Future<void> Function(BridgeCell? next) write,
  ) {
    final (data, row) = (_data, widget.row);
    data
        .cell(row, field.id)
        .edit((_) => cell.kind == .empty ? null : cell, write)
        .then((_) => _changed(), onError: (Object _) => _refused(field.id));
    _changed();
  }

  BridgeAiMark? _mark(BridgeField field) =>
      sameContent(_held(field), cellOf(widget.row, field.id))
      ? markOn(widget.row, field.id)
      : null;

  void _pickedValue(BridgeField field, BridgeCell cell) =>
      _mark(field) != null && sameContent(_held(field), cell)
      ? _data.setCell(widget.row.id, field.id, cell).ignore()
      : _write(field, cell);

  void _changed() {
    if (mounted && !_closed) setState(() {});
  }

  void _refused(String field) {
    final text = !mounted || _typing == field ? null : _texts.remove(field);
    if (text != null) afterBuild(text.dispose);
    _changed();
  }

  void _typeFound(BridgeField field, String text) {
    final (data, row) = (_data, widget.row.id);
    _save(
      field,
      text.isEmpty ? emptyValue : textValue(.text, text),
      (_) => data.typeFound(row, field.id, text),
    );
  }

  void _typed(BridgeField field, String text) {
    final typed = text.trim();
    if (typed == typedText(field, _held(field), _data.numbers)) return;
    if (field.found) return _typeFound(field, typed);
    final value = typedValue(field.kind, typed, _data.numbers, _data.days);
    if (value != null) _write(field, value);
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
    _pickText.text = field.kind == .date
        ? dateText(held?.text ?? '', _data.dayFormat, editing: true)
        : '';
    _picks[field.id]?.show();
  }

  KeyEventResult _key(BridgeField field, KeyEvent event) {
    if (event is KeyUpEvent || _picking) return .ignored;
    final keys = HardwareKeyboard.instance;
    if (keys.isShiftPressed ||
        keys.isMetaPressed ||
        keys.isControlPressed ||
        keys.isAltPressed) {
      return .ignored;
    }
    switch (event.logicalKey) {
      case .enter || .numpadEnter when event is KeyDownEvent:
        return _activate(field) ? .handled : .ignored;
      case .arrowDown when widget.onPast != null:
        field.id == widget.fields.last.id
            ? widget.onPast!()
            : _nodeOf(field.id).nextFocus();
      case .arrowUp when widget.onPast != null:
        _nodeOf(field.id).previousFocus();
      default:
        return .ignored;
    }
    return .handled;
  }

  void _tick(BridgeField field) =>
      _write(field, checkedValue(!(_held(field)?.checked ?? false)));

  bool _activate(BridgeField field) {
    switch (field.kind) {
      case .checkbox:
        _tick(field);
      case .date || .select || .link:
        _pick(field);
      case .button:
        final state = _data.views.state;
        if (heldByAgent(state, _data.block, widget.row, field)) return false;
        unawaited(state.press(_data.block, widget.row.id, field.id));
      case .agent:
        openRowAgent(_data.views.state, _data.block, widget.row);
      case .text ||
          .number ||
          .createdBy ||
          .createdTime ||
          .editedBy ||
          .editedTime ||
          .formula ||
          .id ||
          .file:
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

  void _enterDay(BridgeField field, String? day, String typed) {
    if (day != null || typed.isEmpty && _held(field) != null) {
      _write(field, dateValue(day));
    } else if (field.found && typed.isNotEmpty) {
      _typeFound(field, typed);
    }
    _closePick();
  }

  Widget _shown(BridgeField field) => cellFace(
    context,
    data: _data,
    row: widget.row,
    field: field,
    value: _held(field),
    blank: Text(
      field.kind == .agent ? 'Not assigned' : 'Empty',
      style: compactStyle(context.ws.textFaint),
    ),
    onUnassign: () => _write(field, emptyValue),
  );

  Widget _picked(BridgeField field) => AnchoredMenu(
    opener: true,
    controller: _picks.putIfAbsent(field.id, OverlayPortalController.new),
    group: widget.group,
    height: ValuePicker.heightFor(field, _mark(field)) ?? 320,
    onTapOutside: (_) => _closePick(),
    menu: (_) => ValuePicker(
      data: _data,
      row: widget.row,
      field: field,
      mark: _mark(field),
      text: _pickText,
      onWrite: (value) => _pickedValue(field, value),
      onEnter: (day, typed) => _enterDay(field, day, typed),
      onClose: _closePick,
      onTab: (_) => _closePick(),
      onChanged: _changed,
    ),
    child: TapButton(
      key: Key('pick ${field.id}'),
      label: titled(field.name),
      onTap: () => _pick(field),
      child: Align(alignment: .centerLeft, child: _shown(field)),
    ),
  );

  Widget _typedField(BridgeField field) {
    final ws = context.ws;
    final held = _held(field);
    final text = _texts.putIfAbsent(
      field.id,
      () => TextEditingController(text: typedText(field, held, _data.numbers)),
    );
    return Focus(
      onFocusChange: (focused) {
        _typing = focused ? field.id : null;
        if (!focused) _typed(field, text.text);
      },
      onKeyEvent: (_, event) => _key(field, event),
      child: reviewedCell(
        context,
        _data.block,
        widget.row.id,
        field.id,
        kind: field.kind,
        value: held,
        ListenableBuilder(
          listenable: .merge([_nodeOf(field.id), text]),
          builder: (context, _) {
            final address = _nodeOf(field.id).hasFocus
                ? null
                : addressOf(field.address, text.text);
            return Stack(
              children: [
                Semantics(
                  label: titled(field.name),
                  child: TextField(
                    focusNode: _nodeOf(field.id),
                    controller: text,
                    onSubmitted: (typed) {
                      _typed(field, typed);
                      widget.onSubmitted?.call();
                    },
                    textAlign: .left,
                    style: compactStyle(
                      address == null ? ws.text : const Color(0x00000000),
                    ),
                    decoration: .collapsed(
                      hintText: 'Empty',
                      hintStyle: TextStyle(color: ws.textFaint),
                    ),
                  ),
                ),
                if (address != null)
                  Positioned.fill(
                    child: DefaultTextStyle.merge(
                      style: compactStyle(ws.text),
                      child: AddressView(text: text.text, address: address),
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    );
  }

  Widget _value(BridgeField field) => Align(
    alignment: .centerLeft,
    child: switch (field.kind) {
      .text || .number => _typedField(field),
      .checkbox => TapButton(
        behavior: .deferToChild,
        button: false,
        label: titled(field.name),
        onTap: () => _tick(field),
        child: _shown(field),
      ),
      .date || .select || .link => _picked(field),
      _ => _shown(field),
    },
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final fields = Column(
      mainAxisSize: .min,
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
                      Icon(field.shown.icon, size: 14, color: ws.textFaint),
                      const SizedBox(width: WsMetrics.space2),
                      Flexible(
                        child: OneLine(field.name, compactStyle(ws.textMuted)),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: WsMetrics.space2),
                Expanded(
                  child: DefaultTextStyle.merge(
                    style: TextStyle(fontSize: WsMetrics.fsCompact),
                    child: field.kind.typed
                        ? _value(field)
                        : _focusable(field, _value(field)),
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
      clipBehavior: .none,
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
