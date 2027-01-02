import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/several_rows.dart';
import '../search_menu.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'field_panel.dart' show ShownField;
import 'field_rules.dart';
import 'link_menu.dart';
import 'lookup.dart';
import 'menu_field.dart';
import 'row_picks.dart';
import 'table_cells.dart';
import 'table_data.dart';
import '../owns.dart';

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

class _SetFieldMenuState() extends State<SetFieldMenu> with Owns {
  String? _chosen;
  late final _text = own(TextEditingController());
  late final _typing = own(FocusNode(debugLabel: 'Value for several rows'));
  String? _problem;
  ({String typed, List<LinkedTo> rows})? _links;
  int _reads = 0;

  TableData get _data => widget.data;
  int get _count => widget.held.rows.length;

  void _choose(BridgeField field, BridgeHeldInField held) {
    setState(() => _chosen = field.id);
    if (field.kind.typed || field.kind == .date) {
      _text.text = switch (held.same) {
        final same? when same.kind == .date => dateText(
          same.text!,
          _data.dayFormat,
          editing: true,
        ),
        final same? => typedText(field, same, _data.numbers),
        null => '',
      };
      _text.selection = .new(baseOffset: 0, extentOffset: _text.text.length);
    }
    if (field.kind.typed) afterBuild(_typing.requestFocus);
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

  BridgeHeldInField? _heldIn(String? field) =>
      widget.held.fields.where((held) => held.field == field).firstOrNull;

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
          icon: field.shown.icon,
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
              label: titled(option.name),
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
    final label =
        '${titled(option.name)}, on $held of ${plural(_count, 'row')}';
    return .custom(
      label: label,
      key: ValueKey('set value ${option.id}'),
      leading: PickBox(
        ticked: all ? true : (held == 0 ? false : null),
        label: label,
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

  Widget _linked(BridgeField field, String heading) => FloatingPanel(
    width: 280,
    constraints: const BoxConstraints(maxHeight: 320),
    child: SearchMenu(
      searchKey: const Key('link search'),
      hint: 'Find a row',
      empty: 'No rows yet',
      onClose: widget.onClose,
      find: (typed) => _linkRows(field, heading, typed),
    ),
  );

  Found _linkRows(BridgeField field, String heading, String typed) {
    final read = _links;
    if (read == null || read.typed != typed) {
      return .later(() async {
        final asked = ++_reads;
        final rows = await linkedTo(_data.read, field.link!, typed);
        if (asked != _reads) return const Found([]);
        _links = (typed: typed, rows: rows);
        return _linkRows(field, heading, typed);
      });
    }
    final held = _heldIn(field.id)!;
    return Found(
      heading: heading,
      [
        for (final row in read.rows)
          _linkRow(field, row, _heldBy(held, row.id)),
      ],
      last: [if (read.rows.isNotEmpty) const MenuDivider(), _clear(field)],
    );
  }

  MenuRow _linkRow(BridgeField field, LinkedTo row, int held) {
    final all = held == _count;
    final value = linksValue([BridgeLinkedRow(id: row.id, name: row.name)]);
    return MenuRow(
      key: ValueKey('link choice ${row.id}'),
      lead: row.shownId,
      label: row.name,
      detail: held == 0 || all ? null : '$held of $_count',
      checked: all,
      onTap: () => field.several
          ? _change(field, value, titled(row.name), on: !all)
          : _set(field, all ? emptyValue : value),
    );
  }

  void _write(BridgeField field) {
    final typed = _text.text;
    final value = typedValue(field, typed, _data.numbers, _data.days);
    if (value != null) return _set(field, value);
    setState(() => _problem = misfit(field.kind, typed.trim()));
    _typing.requestFocus();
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
          menuField(
            ws,
            height: widget.tall ? touchTarget : WsMetrics.rowMenu,
            child: TextField(
              contextMenuBuilder: fieldToolbar,
              key: const Key('set value'),
              controller: _text,
              focusNode: _typing,
              style: uiStyle(ws.text),
              keyboardType: field.kind == .number
                  ? const .numberWithOptions(signed: true, decimal: true)
                  : null,
              onSubmitted: (_) => _write(field),
              decoration: .collapsed(hintText: titled(field.name)),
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
    allowTime: true,
    text: _text,
    locale: _data.days,
    onPick: (day) => _set(field, dateValue(day)),
    onEnter: (day, typed) {
      if (day != null || typed.isEmpty) _set(field, dateValue(day));
    },
    onClose: widget.onClose,
    onTab: (_) => widget.onClose(),
  );

  @override
  Widget build(BuildContext context) {
    final field = _data.database.fields.byId(_chosen);
    final held = _heldIn(_chosen);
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
        .link => _linked(field, heading),
        _ => _typed(field, heading),
      },
    );
  }
}
