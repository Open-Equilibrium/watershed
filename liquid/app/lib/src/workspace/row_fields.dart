import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../text.dart';
import '../rust/api/history.dart' show BridgeObjectChange;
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
import 'unsaved_value.dart';
import 'value_change.dart';
import 'value_picker.dart';

class const RowFields({
  super.key,
  required final TableData data,
  required final BridgeRow row,
  required final List<BridgeField> fields,
  required final Object group,
  final VoidCallback? onSubmitted,
  final VoidCallback? onPast,
  final Map<String, BridgeObjectChange> marks = const {},
}) extends StatefulWidget {
  @override
  State<RowFields> createState() => _RowFieldsState();
}

class _RowFieldsState() extends State<RowFields> with Owns {
  final _picks = <String, OverlayPortalController>{};
  final _nodes = <String, FocusNode>{};
  late final _pickText = own(EntryText());
  final _texts = <String, EntryText>{};
  BridgeField? _day;
  final _before = <String, BridgeCell>{};

  void _begin(BridgeField field) {
    final prior = _data.views.state.pendingValues.unread(
      _data.block,
      widget.row,
      field.id,
    );
    _before[field.id] =
        (prior?.from != null && _refused(field) ? prior!.from : _held(field)) ??
        emptyValue;
  }

  bool _refused(BridgeField field) =>
      _data.views.state.pendingValues.refusal(
        _data.block,
        widget.row.id,
        field.id,
      ) !=
      null;

  void _discard(BridgeField field) {
    _data.views.state.pendingValues.discard((
      table: _data.block,
      row: widget.row.id,
    ), field.id);
    _texts[field.id]?.edited = false;
  }

  late final VoidCallback _finished;

  @override
  void initState() {
    super.initState();
    final state = _data.views.state;
    listen(state.pendingValues, () {
      final at = (table: _data.block, row: widget.row.id);
      if (state.pendingValues.touched.contains(at)) setState(() {});
    });
    _finished = state.finishing.addFitting(_keepTyped);
  }

  bool _keepTyped() {
    final typed = [for (final field in _data.database.fields) _typed(field)];
    return _enterDay() && typed.every((fits) => fits);
  }

  @override
  void dispose() {
    _finished();
    _keepTyped();
    for (final node in _nodes.values) {
      node.dispose();
    }
    for (final typed in _texts.values) {
      typed.dispose();
    }
    super.dispose();
  }

  TableData get _data => widget.data;

  FocusNode _nodeOf(String field) => _nodes.putIfAbsent(
    field,
    () => FocusNode(debugLabel: 'Row field $field'),
  );

  bool get _picking => _picks.values.any((pick) => pick.isShowing);

  BridgeCell? _held(BridgeField field) => _data.shown(widget.row, field.id);

  Future<void> _write(BridgeField field, BridgeCell cell) =>
      _data.setCell(widget.row.id, field.id, cell);

  BridgeAiMark? _mark(BridgeField field) =>
      sameContent(_held(field), cellOf(widget.row, field.id))
      ? markOn(widget.row, field.id)
      : null;

  bool _invalidNumber(BridgeField field, String text) =>
      field.kind == .number &&
      !field.found &&
      typedValue(field.kind, text.trim(), _data.numbers, _data.days) == null;

  EntryText _textOf(BridgeField field, String shown) {
    final held = _texts[field.id];
    if (held != null) {
      if (held.edited) return held;
      if (held.text == shown) {
        _begin(field);
        return held;
      }
      afterBuild(held.dispose);
    }
    _begin(field);
    return _texts[field.id] = EntryText()..begin(shown);
  }

  bool _typed(BridgeField field) {
    final held = _texts[field.id];
    if (held == null || !held.edited) return true;
    final text = held.text.trim();
    final value = typedValue(field.kind, text, _data.numbers, _data.days);
    if (value == null && !field.found) return false;
    held.edited = false;
    (field.found
            ? _typeFound(field, text)
            : _data
                  .setCell(
                    widget.row.id,
                    field.id,
                    value!,
                    from: _before[field.id],
                    typed: text,
                  )
                  .then<void>((_) {}))
        .onError((_, _) {
          if (mounted && _nodeOf(field.id).hasFocus) held.edited = true;
        });
    return true;
  }

  Future<void> _typeFound(BridgeField field, String text) {
    final TableData(:views, :typeFound) = _data;
    return typeFound(
      widget.row.id,
      field.id,
      text,
      from: _before[field.id],
    ).then(
      (_) {},
      onError: (Object error) {
        views.state.refused(error);
        throw error;
      },
    );
  }

  void _closePick({bool back = true}) {
    _day = null;
    for (final MapEntry(key: field, value: pick) in _picks.entries) {
      if (!pick.isShowing) continue;
      pick.hide();
      if (back) _nodeOf(field).requestFocus();
    }
  }

  void _pick(BridgeField field) {
    _closePick();
    _day = field.kind == .date ? field : null;
    _begin(field);
    final prior = _data.views.state.pendingValues.unread(
      _data.block,
      widget.row,
      field.id,
    );
    _pickText.begin(
      _day == null ? '' : prior?.typed ?? _data.shownDay(_held(field)),
    );
    _picks[field.id]?.show();
  }

  KeyEventResult _key(BridgeField field, KeyEvent event) {
    if (event is KeyUpEvent) return .ignored;
    if (event.logicalKey == .escape &&
        (_refused(field) ||
            _invalidNumber(field, _texts[field.id]?.text ?? ''))) {
      setState(() => _discard(field));
      _closePick();
      return .handled;
    }
    if (_picking) {
      if (event.logicalKey != .escape) return .ignored;
      _closePick();
      return .handled;
    }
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
      _write(field, checkedValue(!(_held(field)?.checked ?? false))).ignore();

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

  bool _enterDay({bool confirm = false, bool told = false}) {
    final field = _day;
    if (field == null) return true;
    final problem = _data.enterDay(
      widget.row,
      field,
      _pickText,
      confirm: confirm,
      from: _before[field.id],
      onFound: (typed) => _typeFound(field, typed).ignore(),
    );
    if (problem == null) return true;
    if (!told) _data.views.state.report(problem);
    return false;
  }

  void _leaveDay({bool confirm = false}) {
    if (_enterDay(confirm: confirm, told: true)) _closePick();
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
    onUnassign: () => _write(field, emptyValue).ignore(),
  );

  void _cancelPick(BridgeField field) {
    if (_refused(field)) _discard(field);
    _closePick();
  }

  Widget _picked(BridgeField field) => AnchoredMenu(
    opener: true,
    controller: _picks.putIfAbsent(field.id, OverlayPortalController.new),
    group: widget.group,
    height: ValuePicker.heightFor(field, _mark(field)) ?? 320,
    onClose: () => _cancelPick(field),
    onLeave: () {
      _enterDay();
      _closePick(back: false);
    },
    menu: (_) => ValuePicker(
      data: _data,
      row: widget.row,
      field: field,
      mark: _mark(field),
      text: _pickText,
      onEnter: (_, _) => _leaveDay(confirm: true),
      onClose: () => _cancelPick(field),
      onTab: (_) => _leaveDay(),
    ),
    child: _markedValue(
      field,
      TapButton(
        key: Key('pick ${field.id}'),
        focusable: false,
        label: titled(field.name),
        onTap: () => _pick(field),
        child: Align(alignment: .centerLeft, child: _shown(field)),
      ),
    ),
  );

  Widget _typedField(BridgeField field) {
    final ws = context.ws;
    final held = _held(field);
    final prior = _data.views.state.pendingValues.unread(
      _data.block,
      widget.row,
      field.id,
    );
    final text = _textOf(
      field,
      prior?.typed ??
          (held?.kind == .number && !_nodeOf(field.id).hasFocus
              ? fieldNumberText(field.format, _data.numbers, held!.number)
              : typedText(field, held, _data.numbers)),
    );
    return Focus(
      onFocusChange: (focused) {
        if (!mounted || (focused && field.kind != .number)) return;
        if (!focused) _typed(field);
        setState(() {});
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
            final editor = Stack(
              children: [
                Semantics(
                  label: titled(field.name),
                  child: TextField(
                    focusNode: _nodeOf(field.id),
                    controller: text,
                    onSubmitted: (_) {
                      _typed(field);
                      widget.onSubmitted?.call();
                    },
                    textAlign: .left,
                    style: compactStyle(
                      address == null ? ws.text : const Color(0x00000000),
                    ),
                    decoration: .collapsed(hintText: 'Empty'),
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
            if (field.kind != .number) return editor;
            return Row(
              children: [
                Expanded(child: editor),
                if (text.edited && _invalidNumber(field, text.text))
                  Flexible(
                    child: OneLine(
                      '“${text.text}” is no number.',
                      compactStyle(ws.danger),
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
    .date || .select || .link => _picked(field),
    _ => _markedValue(
      field,
      Align(alignment: .centerLeft, child: _entry(field)),
    ),
  };

  Widget _markedValue(BridgeField field, Widget child) => unsavedMarked(
    _data.views.state,
    _data.block,
    widget.row.id,
    field.id,
    child,
  );

  Widget _entry(BridgeField field) => switch (field.kind) {
    .text || .number => _typedField(field),
    .checkbox => TapButton(
      behavior: .deferToChild,
      button: false,
      focusable: false,
      label: titled(field.name),
      onTap: () => _tick(field),
      child: _shown(field),
    ),
    _ => _shown(field),
  };
  static Widget _marked(BridgeObjectChange mark) => ValueChange(
    before: mark.before ?? '',
    after: mark.after ?? '',
    style: const TextStyle(fontSize: WsMetrics.fsCompact),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final fields = Column(
      mainAxisSize: .min,
      children: [
        for (final field in widget.fields)
          ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 30),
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
                    child: switch (widget.marks[field.id]) {
                      final mark? => _marked(mark),
                      null when field.kind.typed => _value(field),
                      null => _focusable(field, _value(field)),
                    },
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
