import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'ai_value.dart';
import 'cell_values.dart';
import 'cell_pickers.dart';
import 'field_panel.dart' show fieldKindIcon;
import 'link_cells.dart';
import 'lookup.dart';
import 'pending_setup.dart';
import 'same_content.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

class RowPopover extends StatefulWidget {
  const RowPopover({
    super.key,
    required this.data,
    required this.row,
    required this.onClose,
    required this.group,
  });

  final TableData data;
  final BridgeRow row;
  final VoidCallback onClose;

  final Object group;

  static const width = 360.0;

  @override
  State<RowPopover> createState() => _RowPopoverState();
}

class _RowPopoverState extends State<RowPopover> {
  final _focus = FocusNode(debugLabel: 'Row popover');
  final _picks = <String, OverlayPortalController>{};
  final _pickText = TextEditingController();
  final _texts = <String, TextEditingController>{};
  String? _typing;
  bool _closed = false;

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _closed = true;
    final typing = _data.database.fields.byId(_typing);
    if (typing != null) _typed(typing, _texts[typing.id]!.text);
    _focus.dispose();
    _pickText.dispose();
    for (final text in _texts.values) {
      text.dispose();
    }
    super.dispose();
  }

  TableData get _data => widget.data;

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

  BridgeAiMark? _mark(BridgeField field) =>
      sameContent(_held(field), cellOf(widget.row, field.id))
      ? markOn(widget.row, field.id)
      : null;

  void _pick(BridgeField field, BridgeCell cell) {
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
    for (final pick in _picks.values) {
      if (pick.isShowing) pick.hide();
    }
  }

  void _pickDay(BridgeField field, DateTime? day) {
    _write(
      field,
      day == null
          ? emptyValue
          : textValue(BridgeCellKind.date, storedDays.format(day)),
    );
    _closePick();
  }

  Widget _shown(BridgeField field, BridgeCell? held) => AiValue(
    state: _data.views.state,
    mark: _mark(field),
    named: true,
    child: _plain(field, held),
  );

  Widget _plain(BridgeField field, BridgeCell? held) {
    final empty = switch (field.kind) {
      BridgeFieldKind.checkbox || BridgeFieldKind.formula => false,
      BridgeFieldKind.link => held == null || held.links.isEmpty,
      _ => held == null,
    };
    return empty
        ? Text('Empty', style: compactStyle(context.ws.textFaint))
        : CellView(
            cell: held,
            kind: field.kind,
            options: _data.options,
            numbers: _data.numbers,
            days: _data.dayFormat,
            format: field.format,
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
      onTap: () {
        _closePick();
        final day = field.kind == BridgeFieldKind.date
            ? DateTime.tryParse(held?.text ?? '')
            : null;
        _pickText.text = day == null ? '' : _data.dayFormat.format(day);
        _picks[field.id]?.show();
      },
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
      child: TextField(
        controller: text,
        onSubmitted: (typed) {
          _typed(field, typed);
          _focus.requestFocus();
        },
        textAlign: TextAlign.left,
        style: compactStyle(ws.text),
        decoration: InputDecoration.collapsed(
          hintText: 'Empty',
          hintStyle: TextStyle(color: ws.textFaint),
        ),
      ),
    );
  }

  Widget _value(BridgeField field) {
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
        height: SelectPicker.heightFor(field.options.length, _mark(field)),
        menu: () => SelectPicker(
          field: field,
          text: _pickText,
          mark: _mark(field),
          onClear: () => _pick(field, emptyValue),
          onPick: (option) =>
              _pick(field, textValue(BridgeCellKind.select, option.id)),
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
      BridgeFieldKind.agent => AgentCell(
        state: _data.views.state,
        table: _data.block,
        row: widget.row.id,
        title: rowTitle(widget.row, _data.database),
        worker: workerOn(widget.row),
        fields: _data.database.fields,
        onRemove: () => _write(field, emptyValue),
        empty: Text('Not assigned', style: compactStyle(context.ws.textFaint)),
      ),
      BridgeFieldKind.formula || BridgeFieldKind.file => _shown(field, held),
    };
    return Align(alignment: Alignment.centerLeft, child: value);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Focus(
      focusNode: _focus,
      onKeyEvent: (_, event) {
        if (event is KeyDownEvent &&
            event.logicalKey == LogicalKeyboardKey.escape) {
          widget.onClose();
          return KeyEventResult.handled;
        }
        return KeyEventResult.ignored;
      },
      child: FloatingPanel(
        key: const Key('row popover'),
        width: RowPopover.width,
        padding: const EdgeInsets.all(WsMetrics.space3),
        child: Material(
          type: MaterialType.transparency,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      rowTitle(widget.row, _data.database),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsProse,
                        fontWeight: WsMetrics.fwSemibold,
                        color: ws.text,
                      ),
                    ),
                  ),
                  MoreMenu(
                    key: const Key('row popover actions'),
                    items: [
                      (
                        LucideIcons.trash,
                        'Delete row',
                        () {
                          widget.onClose();
                          _data
                              .write(
                                _data.change(
                                  BridgeMutationKind.removeRow,
                                  row: widget.row.id,
                                ),
                              )
                              .ignore();
                        },
                      ),
                    ],
                  ),
                ],
              ),
              const SizedBox(height: WsMetrics.space2),
              Flexible(
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (final field in _data.database.fields)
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
                                  style: TextStyle(
                                    fontSize: WsMetrics.fsCompact,
                                  ),
                                  child: _value(field),
                                ),
                              ),
                            ],
                          ),
                        ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class LinkMenu extends StatefulWidget {
  const LinkMenu({
    super.key,
    required this.data,
    required this.field,
    required this.row,
    required this.done,
  });

  final TableData data;
  final BridgeField field;
  final BridgeRow row;
  final VoidCallback done;

  @override
  State<LinkMenu> createState() => _LinkMenuState();
}

class _LinkMenuState extends State<LinkMenu> {
  late String? _table = widget.field.link;
  final _names = <String, String>{};

  PendingSetup<BridgeCell?> get _cell =>
      widget.data.cell(widget.row, widget.field.id);
  List<BridgeLinkedRow> get _links => _cell.value?.links ?? const [];
  List<LinkChoice>? _choices;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final table = _table;
    final choices = table == null
        ? [
            for (final known in (await widget.data.read(
              query(BridgeQueryKind.tables),
            )).tables)
              (id: known.id, name: known.name),
          ]
        : await _rows(table);
    for (final choice in choices) {
      _names[choice.id] = choice.name;
    }
    if (mounted) setState(() => _choices = choices);
  }

  Future<List<LinkChoice>> _rows(String table) async {
    final first = (await widget.data.read(
      query(BridgeQueryKind.database, block: table),
    )).database?.fields.firstOrNull;
    final rows = (await widget.data.read(
      query(BridgeQueryKind.rows, block: table, limit: 200),
    )).rows;
    return [
      for (final row in rows)
        (
          id: row.id,
          name:
              row.cells
                  .where((cell) => cell.field == first?.id)
                  .firstOrNull
                  ?.value
                  .text ??
              '',
        ),
    ];
  }

  void _chooseTable(String table) {
    _table = table;
    _choices = null;
    widget.data
        .write(
          widget.data.change(
            BridgeMutationKind.setFieldLink,
            field: widget.field.id,
            link: table,
          ),
        )
        .ignore();
    unawaited(_load());
  }

  void _toggle(String id) {
    final (data, links) = (widget.data, _links);
    final others = links.where((link) => link.id != id).toList();
    final on = others.length == links.length;
    final change = data.change(
      BridgeMutationKind.linkRow,
      row: widget.row.id,
      field: widget.field.id,
      link: id,
      on: on,
    );
    final shown = BridgeCell(
      kind: BridgeCellKind.links,
      number: 0,
      checked: false,
      files: const [],
      links: [
        ...others,
        if (on) BridgeLinkedRow(id: id, name: _names[id] ?? ''),
      ],
    );
    _cell
        .edit(
          (_) => shown,
          (_) => data.views.write(change, const [], shouldReport: unreported),
        )
        .onError((Object _, _) {})
        .whenComplete(_changed);
    _changed();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final choices = _choices;
    if (choices == null) return const SizedBox(width: 280, height: 40);
    final linked = _table != null;
    return LinkPicker(
      heading: linked ? 'Linked rows' : 'Link to a table',
      choices: choices,
      chosen: linked ? {for (final link in _links) link.id} : const {},
      onChoose: (id) {
        if (linked) {
          _toggle(id);
        } else {
          _chooseTable(id);
        }
      },
      onChangeTable: linked
          ? () {
              _table = null;
              setState(() => _choices = null);
              unawaited(_load());
            }
          : null,
    );
  }
}
