import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/calculation.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_pickers.dart';
import 'explorer.dart' show untitled;
import 'field_panel.dart' show fieldKindIcon;
import 'focus_gate.dart';
import 'link_cells.dart';
import 'table_cells.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

class TableData {
  const TableData({
    required this.page,
    required this.block,
    required this.database,
    required this.read,
    required this.write,
    required this.press,
    required this.numbers,
    required this.days,
    required this.beginRequest,
    required this.isCurrent,
  });

  final String page;
  final String block;
  final BridgeDatabase database;
  final Future<BridgeAnswer> Function(BridgeQuery query) read;
  final Future<BridgeApplied> Function(BridgeMutation change) write;
  final Future<void> Function(String row, String field) press;
  final NumberFormat numbers;
  final String days;
  final Object Function() beginRequest;
  final bool Function(Object request) isCurrent;

  Map<String, BridgeOption> get options => {
    for (final field in database.fields)
      for (final option in field.options) option.id: option,
  };

  BridgeMutation change(
    BridgeMutationKind kind, {
    String? row,
    String? field,
    BridgeCell? cell,
    String? text,
    String? after,
    bool last = false,
    int color = 0,
    BridgeFieldKind? fieldKind,
    String? link,
  }) => mutation(
    kind,
    page: page,
    block: block,
    row: row,
    field: field,
    cell: cell,
    text: text,
    after: after,
    last: last,
    color: color,
    fieldKind: fieldKind,
    link: link,
  );

  Future<void> setCell(String row, String field, BridgeCell cell) => write(
    change(BridgeMutationKind.setCell, row: row, field: field, cell: cell),
  );

  Future<BridgeApplied> typeCell(
    String row,
    BridgeField field,
    BridgeCell cell,
  ) async {
    final typed =
        field.kind == BridgeFieldKind.text &&
            cell.kind == BridgeCellKind.text &&
            (cell.text ?? '').isNotEmpty
        ? firstValueKind(cell.text!, numbers, days)
        : null;
    final filled = typed == null
        ? null
        : await read(
            query(
              BridgeQueryKind.rows,
              block: block,
              limit: 0,
              filters: [
                BridgeFilter(field: field.id, matches: BridgeMatch.notEmpty),
              ],
            ),
          );
    return filled != null && filled.count == 0
        ? write(
            change(
              BridgeMutationKind.setFirstCell,
              row: row,
              field: field.id,
              fieldKind: typed!.kind,
              cell: typed.cell,
            ),
          )
        : write(
            change(
              BridgeMutationKind.setCell,
              row: row,
              field: field.id,
              cell: cell,
            ),
          );
  }

  Future<String?> addRow(Map<String, BridgeCell> cells) async {
    final added = await write(change(BridgeMutationKind.addRow, last: true));
    for (final MapEntry(key: field, value: cell) in cells.entries) {
      await setCell(added.row!, field, cell);
    }
    return added.row;
  }
}

BridgeCell? cellOf(BridgeRow row, String field) {
  if (row.cells.where((cell) => cell.field == field).firstOrNull
      case final held?) {
    return held.value;
  }
  final computed = row.computed
      .where((value) => value.field == field)
      .firstOrNull;
  return switch (computed?.kind) {
    null || BridgeValueKind.blank => null,
    BridgeValueKind.number => BridgeCell(
      links: const [],
      kind: BridgeCellKind.number,
      number: computed!.number,
      checked: false,
      files: const [],
    ),
    _ => BridgeCell(
      links: const [],
      kind: BridgeCellKind.text,
      text: computed!.value,
      number: 0,
      checked: false,
      files: const [],
    ),
  };
}

String rowTitle(BridgeRow row, BridgeDatabase database) {
  final first = database.fields.firstOrNull;
  final text = first == null ? null : cellOf(row, first.id)?.text;
  return text == null || text.isEmpty ? untitled : text;
}

const emptyValue = BridgeCell(
  links: [],
  kind: BridgeCellKind.empty,
  number: 0,
  checked: false,
  files: [],
);

BridgeCell textValue(BridgeCellKind kind, String text) => BridgeCell(
  links: const [],
  kind: kind,
  text: text,
  number: 0,
  checked: false,
  files: const [],
);

class RowPopover extends StatefulWidget {
  const RowPopover({
    super.key,
    required this.data,
    required this.row,
    required this.onClose,
    required this.group,
    this.request,
  });

  final TableData data;
  final BridgeRow row;
  final VoidCallback onClose;

  final Object group;
  final Object? request;

  static const width = 360.0;

  @override
  State<RowPopover> createState() => _RowPopoverState();
}

class _RowPopoverState extends State<RowPopover> {
  final _focus = FocusNode(debugLabel: 'Row popover');
  final _picks = <String, OverlayPortalController>{};
  final _pickText = TextEditingController();
  Object? _pickRequest;
  final _texts = <String, TextEditingController>{};
  final _typedLast = <String, String>{};

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(widget.request, _focus);
    });
  }

  @override
  void dispose() {
    for (final field in _data.database.fields) {
      if (_texts[field.id] case final text?) _typed(field, text.text);
    }
    _focus.dispose();
    _pickText.dispose();
    for (final text in _texts.values) {
      text.dispose();
    }
    super.dispose();
  }

  TableData get _data => widget.data;

  void _write(BridgeField field, BridgeCell cell) => unawaited(
    _data
        .typeCell(widget.row.id, field, cell)
        .then((_) {}, onError: (Object _) {}),
  );

  void _typed(BridgeField field, String text) {
    final trimmed = text.trim();
    if (_typedLast[field.id] == trimmed) return;
    _typedLast[field.id] = trimmed;
    final held = cellOf(widget.row, field.id);
    if (field.kind == BridgeFieldKind.number) {
      final number = trimmed.isEmpty ? null : _data.numbers.tryParse(trimmed);
      if (trimmed.isNotEmpty && number == null) return;
      if (number == null) {
        if (held != null) _write(field, emptyValue);
      } else if (held?.number != number) {
        _write(
          field,
          BridgeCell(
            links: const [],
            kind: BridgeCellKind.number,
            number: number.toDouble(),
            checked: false,
            files: const [],
          ),
        );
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

  Widget _value(BridgeField field) {
    final ws = context.ws;
    final held = cellOf(widget.row, field.id);
    final days = shownDays(_data.days);
    switch (field.kind) {
      case BridgeFieldKind.text || BridgeFieldKind.number:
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
            if (!focused) _typed(field, text.text);
          },
          child: TextField(
            controller: text,
            onSubmitted: (typed) {
              _typed(field, typed);
              _focus.requestFocus();
            },
            textAlign: TextAlign.left,
            style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
            decoration: InputDecoration.collapsed(
              hintText: 'Empty',
              hintStyle: TextStyle(color: ws.textFaint),
            ),
          ),
        );
      case BridgeFieldKind.checkbox:
        return Align(
          alignment: Alignment.centerLeft,
          child: GestureDetector(
            onTap: () => _write(
              field,
              BridgeCell(
                links: const [],
                kind: BridgeCellKind.checkbox,
                number: 0,
                checked: !(held?.checked ?? false),
                files: const [],
              ),
            ),
            child: CellView(
              cell:
                  held ??
                  const BridgeCell(
                    links: [],
                    kind: BridgeCellKind.checkbox,
                    number: 0,
                    checked: false,
                    files: [],
                  ),
              kind: field.kind,
              options: const {},
              format: field.format,
              numbers: _data.numbers,
              days: days,
            ),
          ),
        );
      case BridgeFieldKind.select || BridgeFieldKind.date:
        final date = field.kind == BridgeFieldKind.date;
        final shown = held == null
            ? Text(
                'Empty',
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  color: ws.textFaint,
                ),
              )
            : CellView(
                cell: held,
                kind: field.kind,
                options: _data.options,
                numbers: _data.numbers,
                days: days,
                format: field.format,
              );
        return AnchoredMenu(
          controller: _picks.putIfAbsent(field.id, OverlayPortalController.new),
          group: widget.group,
          height: date
              ? DatePicker.height
              : SelectPicker.heightFor(field.options.length),
          onTapOutside: (_) => _closePick(),
          menu: (_) => date
              ? DatePicker(
                  request: _pickRequest,
                  text: _pickText,
                  locale: _data.days,
                  onDay: (day) {
                    _write(
                      field,
                      textValue(BridgeCellKind.date, storedDays.format(day)),
                    );
                    _closePick();
                  },
                  onEnter: () {
                    final typed = _pickText.text.trim();
                    final day = parseDay(typed, _data.days);
                    if (typed.isEmpty) {
                      if (held != null) _write(field, emptyValue);
                    } else if (day != null) {
                      _write(
                        field,
                        textValue(BridgeCellKind.date, storedDays.format(day)),
                      );
                    }
                    _closePick();
                  },
                  onClear: () {
                    _write(field, emptyValue);
                    _closePick();
                  },
                  onClose: _closePick,
                  onTab: (_) => _closePick(),
                )
              : SelectPicker(
                  field: field,
                  request: _pickRequest,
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
          child: GestureDetector(
            key: Key('pick ${field.id}'),
            behavior: HitTestBehavior.opaque,
            onTap: () {
              _closePick();
              final day = date ? DateTime.tryParse(held?.text ?? '') : null;
              final typed = day == null ? '' : days.format(day);
              _pickText.text = typed;
              _pickRequest = widget.data.beginRequest();
              _picks[field.id]?.show();
            },
            child: Align(alignment: Alignment.centerLeft, child: shown),
          ),
        );
      case BridgeFieldKind.link:
        return AnchoredMenu(
          controller: _picks.putIfAbsent(field.id, OverlayPortalController.new),
          group: widget.group,
          height: 320,
          onTapOutside: (_) => _closePick(),
          menu: (_) => LinkMenu(
            key: ValueKey('link menu ${field.id}'),
            data: _data,
            field: field,
            row: widget.row.id,
            held: held?.links ?? const [],
            done: _closePick,
          ),
          child: GestureDetector(
            key: Key('pick ${field.id}'),
            behavior: HitTestBehavior.opaque,
            onTap: () {
              _closePick();
              _pickRequest = widget.data.beginRequest();
              _picks[field.id]?.show();
            },
            child: Align(
              alignment: Alignment.centerLeft,
              child: held == null || held.links.isEmpty
                  ? Text(
                      'Empty',
                      style: TextStyle(
                        fontSize: WsMetrics.fsCompact,
                        color: ws.textFaint,
                      ),
                    )
                  : LinkChips(links: held.links),
            ),
          ),
        );
      case BridgeFieldKind.button:
        return Align(
          alignment: Alignment.centerLeft,
          child: CellButton(
            label: field.name,
            onPressed: () => unawaited(_data.press(widget.row.id, field.id)),
          ),
        );
      case BridgeFieldKind.formula:
        return Align(
          alignment: Alignment.centerLeft,
          child: CellView(
            cell: held,
            kind: field.kind,
            options: const {},
            numbers: _data.numbers,
            days: days,
            format: field.format,
          ),
        );
      case BridgeFieldKind.file:
        return Align(
          alignment: Alignment.centerLeft,
          child: held == null
              ? Text(
                  'Empty',
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    color: ws.textFaint,
                  ),
                )
              : CellView(
                  cell: held,
                  kind: field.kind,
                  options: const {},
                  numbers: _data.numbers,
                  days: days,
                ),
        );
    }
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
                          unawaited(
                            _data
                                .write(
                                  _data.change(
                                    BridgeMutationKind.removeRow,
                                    row: widget.row.id,
                                  ),
                                )
                                .then((_) {}, onError: (Object _) {}),
                          );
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
                                        style: TextStyle(
                                          fontSize: WsMetrics.fsCompact,
                                          color: ws.textMuted,
                                        ),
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
    required this.held,
    required this.done,
  });

  final TableData data;
  final BridgeField field;
  final String row;
  final List<BridgeLinkedRow> held;
  final VoidCallback done;

  @override
  State<LinkMenu> createState() => _LinkMenuState();
}

class _LinkMenuState extends State<LinkMenu> {
  late String? _table = widget.field.link;
  late final _chosen = {for (final link in widget.held) link.id};
  late final _names = {for (final link in widget.held) link.id: link.name};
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
    unawaited(
      widget.data
          .write(
            widget.data.change(
              BridgeMutationKind.setFieldLink,
              field: widget.field.id,
              link: table,
            ),
          )
          .then((_) {}, onError: (Object _) {}),
    );
    unawaited(_load());
  }

  void _toggle(String id) {
    final next = {..._chosen};
    if (!next.remove(id)) next.add(id);
    _chosen
      ..clear()
      ..addAll(next);
    final cell = BridgeCell(
      kind: BridgeCellKind.links,
      number: 0,
      checked: false,
      files: const [],
      links: [
        for (final link in next)
          BridgeLinkedRow(id: link, name: _names[link] ?? ''),
      ],
    );
    widget.data
        .setCell(widget.row, widget.field.id, cell)
        .then<void>((_) {}, onError: (Object _) {});
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final choices = _choices;
    if (choices == null) return const SizedBox(width: 280, height: 40);
    final linked = _table != null;
    return LinkPicker(
      heading: linked ? 'Linked rows' : 'Link to a table',
      choices: choices,
      chosen: linked ? _chosen : const {},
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
