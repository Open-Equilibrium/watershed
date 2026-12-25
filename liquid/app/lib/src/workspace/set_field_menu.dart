import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/several_rows.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'field_panel.dart' show fieldKindIcon;
import 'link_cells.dart';
import 'link_menu.dart';
import 'lookup.dart';
import 'row_picks.dart';
import 'table_cells.dart';
import 'table_data.dart';

typedef SetInRows = ({BridgeRegroup change, String told, bool stays});

class const SetFieldMenu({
  super.key,
  required final TableData data,
  required final BridgeHeldInRows held,
  required final ValueChanged<SetInRows> onSet,
  required final VoidCallback onClose,
  final double width = 240,
  final bool tall = false,
}) extends StatefulWidget {
  @override
  State<SetFieldMenu> createState() => _SetFieldMenuState();
}

class _SetFieldMenuState() extends State<SetFieldMenu> {
  String? _chosen;
  final _text = TextEditingController();
  final _typing = FocusNode(debugLabel: 'Value for several rows');
  String? _problem;
  var _links = const <LinkChoice>[];
  var _search = '';
  int _reads = 0;

  TableData get _data => widget.data;
  int get _count => widget.held.rows.length;

  @override
  void dispose() {
    _text.dispose();
    _typing.dispose();
    super.dispose();
  }

  void _choose(BridgeField field, BridgeHeldInField held) {
    setState(() => _chosen = field.id);
    if (field.kind == .link) unawaited(_readLinks(field));
    if (field.kind == .text || field.kind == .number || field.kind == .date) {
      _text.text = switch (held.same) {
        final same? when same.kind == .date => _shown(field, same),
        final same? => typedText(field, same, _data.numbers),
        null => '',
      };
      _text.selection = .new(baseOffset: 0, extentOffset: _text.text.length);
    }
    if (field.kind == .text || field.kind == .number) {
      afterBuild(_typing.requestFocus);
    }
  }

  Future<void> _readLinks(BridgeField field) async {
    final read = ++_reads;
    try {
      final links = await linkChoices(_data, field.link!, _search);
      if (mounted && read == _reads) setState(() => _links = links);
    } on Object catch (error) {
      _data.views.state.readFailed(error);
    }
  }

  String _shown(BridgeField field, BridgeCell value) => switch (value.kind) {
    .links => value.links.map((link) => titled(link.name)).join(', '),
    .checkbox => value.checked ? 'Yes' : 'No',
    _ => cellPlainText(field, value, _data.numbers, _data.dayFormat),
  };

  String _state(BridgeField field, BridgeHeldInField held) =>
      switch (held.same) {
        null => '${held.values} values',
        final same when same.kind != .empty => _shown(field, same),
        _ => field.kind == .checkbox ? 'No' : 'Empty',
      };

  void _set(BridgeField field, BridgeCell value) {
    final name = titled(field.name);
    final empty = value.kind == .empty;
    widget.onSet((
      change: BridgeRegroup(field: field.id, value: value),
      told: empty ? 'Cleared $name' : 'Set $name to ${_shown(field, value)}',
      stays: false,
    ));
  }

  void _change(
    BridgeField field,
    BridgeCell value,
    String named, {
    required bool on,
  }) => widget.onSet((
    change: BridgeRegroup(
      field: field.id,
      value: on ? value : emptyValue,
      from: on ? emptyValue : value,
    ),
    told: on
        ? 'Added $named to ${titled(field.name)}'
        : 'Removed $named from ${titled(field.name)}',
    stays: true,
  ));

  int _heldBy(BridgeHeldInField held, String id) =>
      held.parts.where((part) => part.id == id).firstOrNull?.rows ?? 0;

  Menu _menu(List<MenuEntry> entries) =>
      Menu(width: widget.width, tall: widget.tall, entries: entries);

  Widget _fields() => _menu([
    for (final held in widget.held.fields)
      if (_data.database.fields.byId(held.field) case final field?
          when field.kind != .link || field.link != null)
        MenuRow(
          key: ValueKey('set field ${field.id}'),
          icon: fieldKindIcon(field.kind),
          label: titled(field.name),
          detail: _state(field, held),
          onTap: () => _choose(field, held),
        ),
  ]);

  Widget _options(BridgeField field, BridgeHeldInField held, String heading) =>
      _menu([
        MenuHeading(heading),
        for (final option in field.options)
          if (field.several)
            _several(field, option, _heldBy(held, option.id))
          else
            MenuRow.custom(
              key: ValueKey('set value ${option.id}'),
              checked: held.same?.text == option.id,
              onTap: () => _set(field, textValue(.select, option.id)),
              child: Align(alignment: .centerLeft, child: OptionTag(option)),
            ),
        if (field.options.isNotEmpty) const MenuDivider(),
        _clear(field),
      ]);

  MenuRow _several(BridgeField field, BridgeOption option, int held) {
    final all = held == _count;
    void take() => _change(
      field,
      optionsValue([option.id]),
      titled(option.name),
      on: !all,
    );
    return MenuRow.custom(
      key: ValueKey('set value ${option.id}'),
      leading: PickBox(
        ticked: all ? true : (held == 0 ? false : null),
        label: '${titled(option.name)}, on $held of ${plural(_count, 'row')}',
        onTap: take,
      ),
      onTap: take,
      child: Align(alignment: .centerLeft, child: OptionTag(option)),
    );
  }

  MenuRow _clear(BridgeField field) => MenuRow(
    key: const Key('clear value'),
    label: 'Clear',
    onTap: () => _set(field, emptyValue),
  );

  Widget _checked(BridgeField field, BridgeHeldInField held, String heading) =>
      _menu([
        MenuHeading(heading),
        for (final on in [true, false])
          MenuRow(
            key: ValueKey('set value $on'),
            label: on ? 'Yes' : 'No',
            checked:
                held.values <= 1 &&
                held.same != null &&
                held.same!.checked == on,
            onTap: () => _set(field, checkedValue(on)),
          ),
      ]);

  Widget _linked(BridgeField field, BridgeHeldInField held, String heading) {
    void take(String id) {
      final choice = _links.where((link) => link.id == id).firstOrNull;
      final all = _heldBy(held, id) == _count;
      final value = linksValue([
        BridgeLinkedRow(id: id, name: choice?.name ?? ''),
      ]);
      field.several
          ? _change(field, value, titled(choice?.name), on: !all)
          : _set(field, all ? emptyValue : value);
    }

    return LinkPicker(
      heading: heading,
      choices: _links,
      chosen: {
        for (final part in held.parts)
          if (part.rows == _count) part.id,
      },
      notes: {
        for (final part in held.parts)
          if (part.rows < _count) part.id: '${part.rows} of $_count',
      },
      onChoose: take,
      onClose: widget.onClose,
      onClear: () => _set(field, emptyValue),
      onSearch: (search) {
        _search = search;
        unawaited(_readLinks(field));
      },
    );
  }

  void _write(BridgeField field) {
    final typed = _text.text.trim();
    if (typed.isEmpty) return _set(field, emptyValue);
    if (field.kind == .text) return _set(field, textValue(.text, _text.text));
    double? number;
    try {
      number = _data.numbers.parse(typed).toDouble();
    } on FormatException {
      number = null;
    }
    if (number == null || !number.isFinite) {
      setState(() => _problem = '“$typed” is no number.');
      return _typing.requestFocus();
    }
    _set(field, numberValue(number));
  }

  Widget _typed(BridgeField field, String heading) {
    final ws = context.ws;
    return FloatingPanel(
      width: widget.width,
      padding: const .all(WsMetrics.space3),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space3,
        children: [
          Text(heading, style: smallStyle(ws.textMuted, WsMetrics.fwSemibold)),
          Container(
            height: widget.tall ? touchTarget : WsMetrics.rowMenu,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            alignment: .centerLeft,
            decoration: roundedBox(
              ws.card,
              border: ws.focus,
              width: WsMetrics.focusWidth,
            ),
            child: TextField(
              key: const Key('set value'),
              controller: _text,
              focusNode: _typing,
              style: uiStyle(ws.text),
              keyboardType: field.kind == .number
                  ? const .numberWithOptions(signed: true, decimal: true)
                  : null,
              onSubmitted: (_) => _write(field),
              decoration: .collapsed(
                hintText: titled(field.name),
                hintStyle: TextStyle(color: ws.textFaint),
              ),
            ),
          ),
          if (_problem case final problem?)
            Text(problem, style: smallStyle(ws.danger)),
          Row(
            mainAxisAlignment: .end,
            spacing: WsMetrics.space2,
            children: [
              GhostButton(
                label: 'Clear',
                onPressed: () => _set(field, emptyValue),
              ),
              PrimaryButton(label: 'Set', onPressed: () => _write(field)),
            ],
          ),
        ],
      ),
    );
  }

  Widget _dated(BridgeField field) => DatePicker(
    text: _text,
    locale: _data.days,
    onDay: (day) => _set(field, textValue(.date, storedDays.format(day))),
    onEnter: () {
      final typed = _text.text.trim();
      if (typed.isEmpty) return _set(field, emptyValue);
      final day = parseDay(typed, _data.days);
      if (day != null) _set(field, textValue(.date, storedDays.format(day)));
    },
    onClear: () => _set(field, emptyValue),
    onClose: widget.onClose,
    onTab: (_) {},
  );

  @override
  Widget build(BuildContext context) {
    final field = _data.database.fields.byId(_chosen);
    final held = widget.held.fields
        .where((held) => held.field == _chosen)
        .firstOrNull;
    if (field == null || held == null) {
      return KeyedSubtree(key: const Key('set field menu'), child: _fields());
    }
    final heading = '${titled(field.name)} for ${counted(_count, 'row')}';
    return KeyedSubtree(
      key: ValueKey('value menu ${field.id}'),
      child: switch (field.kind) {
        .select => _options(field, held, heading),
        .checkbox => _checked(field, held, heading),
        .date => _dated(field),
        .link => _linked(field, held, heading),
        _ => _typed(field, heading),
      },
    );
  }
}
