import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import 'address_view.dart';
import 'ai_value.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'field_panel.dart' show ShownField;
import 'link_menu.dart';
import 'lookup.dart';
import 'moved_rows.dart' show movedLinks;
import 'same_content.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'values_menu.dart';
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

class _RowFieldsState() extends State<RowFields> {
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

  void _choose(BridgeField field, BridgeCell cell) {
    _mark(field) != null && sameContent(_held(field), cell)
        ? _data.setCell(widget.row.id, field.id, cell).ignore()
        : _write(field, cell);
    _closePick();
  }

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
    final trimmed = text.trim();
    final held = _held(field);
    if (field.found) {
      if (trimmed != typedText(field, held, _data.numbers)) {
        _typeFound(field, trimmed);
      }
      return;
    }
    if (field.kind == .number) {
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
    _write(field, trimmed.isEmpty ? emptyValue : textValue(.text, trimmed));
  }

  Future<void> _create(BridgeField field, String name) async {
    try {
      final added = await _data.write(
        _data.change(
          .addOption,
          field: field.id,
          text: name,
          color: nextColor(field),
        ),
      );
      _write(field, textValue(.select, added.option!));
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

  bool _activate(BridgeField field) {
    switch (field.kind) {
      case .checkbox:
        _write(field, checkedValue(!(_held(field)?.checked ?? false)));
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

  void _pickDay(BridgeField field, DateTime? day) {
    _write(
      field,
      day == null
          ? emptyValue
          : textValue(
              .date,
              dateInput(
                _pickText.text,
                _data.days,
                held: _held(field)?.text,
                move: day,
              )!,
            ),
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

  Widget _shown(BridgeField field, BridgeCell? held) => AiValue(
    state: _data.views.state,
    mark: _mark(field),
    named: true,
    child: _plain(field, held),
  );

  Widget _plain(BridgeField field, BridgeCell? held) {
    final empty = switch (field.kind) {
      _ when field.kind.fromHistory => false,
      .checkbox || .formula => false,
      .link => held == null || held.links.isEmpty,
      _ => held == null,
    };
    return _reviewed(
      field,
      held,
      empty
          ? Text('Empty', style: compactStyle(context.ws.textFaint))
          : CellView(
              row: widget.row,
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
              moved: movedLinks(_data.views.state, field),
            ),
    );
  }

  Widget _picked(
    BridgeField field,
    BridgeCell? held, {
    required double height,
    required Widget Function() menu,
  }) => AnchoredMenu(
    opener: true,
    controller: _picks.putIfAbsent(field.id, OverlayPortalController.new),
    group: widget.group,
    height: height,
    onTapOutside: (_) => _closePick(),
    menu: (_) => menu(),
    child: TapButton(
      key: Key('pick ${field.id}'),
      label: titled(field.name),
      onTap: () => _pick(field),
      child: Align(alignment: .centerLeft, child: _shown(field, held)),
    ),
  );

  Widget _typedValue(BridgeField field, BridgeCell? held) {
    final ws = context.ws;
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
      child: _reviewed(
        field,
        held,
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

  Widget _value(BridgeField field) => switch (field.kind) {
    .text || .number => _editor(field),
    _ => _focusable(field, _editor(field)),
  };

  Widget _editor(BridgeField field) {
    final held = _held(field);
    final value = switch (field.kind) {
      .text || .number => _typedValue(field, held),
      .checkbox => TapButton(
        behavior: .deferToChild,
        button: false,
        label: titled(field.name),
        onTap: () => _write(field, checkedValue(!(held?.checked ?? false))),
        child: _shown(field, held),
      ),
      .date => _picked(
        field,
        held,
        height: DatePicker.height,
        menu: () => DatePicker(
          allowTime: true,
          held: held?.text,
          text: _pickText,
          locale: _data.days,
          onDay: (day) => _pickDay(field, day),
          onEnter: () {
            final typed = _pickText.text.trim();
            final stored = dateInput(typed, _data.days, held: held?.text);
            final day = DateTime.tryParse(stored?.split('T').first ?? '');
            if (day != null || (typed.isEmpty && held != null)) {
              return _pickDay(field, day);
            }
            if (field.found && typed.isNotEmpty) _typeFound(field, typed);
            _closePick();
          },
          onClear: () => _pickDay(field, null),
          onClose: _closePick,
          onTab: (_) => _closePick(),
        ),
      ),
      .select when field.several => _picked(
        field,
        held,
        height: SelectPicker.heightFor(field.options.length, several: true),
        menu: () => ValuesMenu(
          key: ValueKey('values menu ${field.id}'),
          data: _data,
          field: field,
          row: widget.row,
          text: _pickText,
          onChanged: _changed,
          onClose: _closePick,
          onTab: (_) => _closePick(),
        ),
      ),
      .select => _picked(
        field,
        held,
        height: SelectPicker.heightFor(
          field.options.length,
          mark: _mark(field),
        ),
        menu: () => SelectPicker(
          field: field,
          text: _pickText,
          mark: _mark(field),
          onClear: () => _choose(field, emptyValue),
          onPick: (option) => _choose(field, textValue(.select, option.id)),
          onCreate: (name) {
            unawaited(_create(field, name));
            _closePick();
          },
          onClose: _closePick,
          onTab: (_) => _closePick(),
        ),
      ),
      .link => _picked(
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
      .button => RowButton(
        state: _data.views.state,
        table: _data.block,
        row: widget.row,
        field: field,
      ),
      .agent => _reviewed(
        field,
        held,
        AgentCell(
          state: _data.views.state,
          table: _data.block,
          fields: _data.database.fields,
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
      .createdBy ||
      .createdTime ||
      .editedBy ||
      .editedTime ||
      .formula ||
      .id ||
      .file => _shown(field, held),
    };
    return Align(alignment: .centerLeft, child: value);
  }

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
