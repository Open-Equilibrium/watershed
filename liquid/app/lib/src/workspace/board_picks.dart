part of 'board_layout.dart';

extension _BoardPicks on _BoardLayoutState {
  RowPicks? get _picks => widget.picks;

  bool get _active => _picks?.active ?? false;

  bool get _tapTicks => touchFirst && _active;

  PickedRow _pickedAs(BridgeRow row) =>
      (table: row.table ?? widget.data.block, row: row.id);

  bool? _pickedNow(BridgeRow row) =>
      _active ? _picks!.holds(_pickedAs(row)) : null;

  bool _carriesPicked(BridgeRow row) =>
      (_pickedNow(row) ?? false) && _picks!.count > 1;

  bool _leaves(BridgeRow row) =>
      _dragged != null &&
      _carriesPicked(_dragged!.row) &&
      (_pickedNow(row) ?? false);

  String _named(BridgeField field, BridgeCell value) => groupName(
    field,
    value,
    days: widget.data.dayFormat,
    numbers: widget.data.numbers,
    unit: groupUnitOf(widget.tab),
  );

  void _tick(BridgeRow row, _Cell cell, String card) {
    final picks = _picks;
    if (picks == null) return;
    focusCard(card);
    final anchor = picks.anchor;
    if (HardwareKeyboard.instance.isShiftPressed &&
        anchor is String &&
        _placeOf(anchor)?.cell == cell) {
      _pickTo(cell, cell.rows.indexOf(row));
    } else {
      picks.toggle(_pickedAs(row), card);
    }
  }

  ({_Cell cell, int at})? _placeOf(String card) {
    for (final cell in _cells) {
      final at = cell.rows.indexWhere((row) => _cardKey(row, cell) == card);
      if (at >= 0) return (cell: cell, at: at);
    }
    return null;
  }

  void _pickTo(_Cell cell, int at) {
    final picks = _picks!;
    final card = _cardKey(cell.rows[at], cell);
    final anchor = switch (picks.anchor) {
      final String anchor => _placeOf(anchor),
      _ => null,
    };
    final from = anchor?.cell == cell ? anchor!.at : at;
    if (anchor?.cell != cell) picks.anchor = card;
    picks.extend([
      for (final row in cell.rows.sublist(
        math.min(from, at),
        math.max(from, at) + 1,
      ))
        _pickedAs(row),
    ], card);
    focusCard(card);
  }

  KeyEventResult? _pickKey(String card, KeyEvent event) {
    final (picks, place) = (_picks, _placeOf(card));
    final keys = HardwareKeyboard.instance;
    if (picks == null ||
        place == null ||
        keys.isAltPressed ||
        keys.isControlPressed) {
      return null;
    }
    final (shift, meta) = (keys.isShiftPressed, keys.isMetaPressed);
    final repeated = event is KeyRepeatEvent;
    final (:cell, :at) = place;
    if (event.logicalKey == .space && shift && !meta) {
      if (!repeated) picks.toggle(_pickedAs(cell.rows[at]), card);
      return .handled;
    }
    if (!picks.active) return null;
    final last = cell.rows.length - 1;
    switch (event.logicalKey) {
      case .escape when !shift && !meta:
        picks.clear();
      case .arrowUp when shift:
        _pickTo(cell, meta ? 0 : math.max(0, at - 1));
      case .arrowDown when shift:
        _pickTo(cell, meta ? last : math.min(last, at + 1));
      case .keyA when meta && !shift:
        if (!repeated) {
          unawaited(
            picks.all().then<void>(
              (_) {},
              onError: widget.data.views.state.readFailed,
            ),
          );
        }
      default:
        if (!deletesPicked(context, event)) {
          return keyWhilePicked(event, inCells: false);
        }
        if (!repeated) {
          unawaited(
            deletePicked(
              context,
              widget.data.views.state,
              widget.data.block,
              picks,
            ),
          );
        }
    }
    return .handled;
  }

  Widget? _corner(BridgeRow row, _Cell cell, String card) {
    final picks = _picks;
    if (picks == null) return null;
    return ValueListenableBuilder(
      valueListenable: _hovered,
      builder: (context, hovered, box) => _active || hovered == card
          ? box!
          : const SizedBox.square(dimension: PickBox.size),
      child: PickBox(
        key: ValueKey('pick $card'),
        ticked: _pickedNow(row) ?? false,
        label: 'Select ${rowTitle(row, widget.data.of(row).database)}',
        onTap: () => _tick(row, cell, card),
      ),
    );
  }

  Widget _pickable(BridgeRow row, _Cell cell, String card, Widget shown) =>
      MouseRegion(
        onEnter: (_) => _hovered.value = card,
        onExit: (_) {
          if (_hovered.value == card) _hovered.value = null;
        },
        child: Stack(
          children: [
            shown,
            if (_tapTicks)
              Positioned.fill(
                child: GestureDetector(
                  behavior: .opaque,
                  onTap: () => _tick(row, cell, card),
                ),
              ),
          ],
        ),
      );

  Widget _stacked(Widget face) {
    final ws = context.ws;
    return Stack(
      clipBehavior: .none,
      children: [
        Positioned.fill(
          child: Transform.translate(
            offset: const Offset(WsMetrics.space2, WsMetrics.space2),
            child: DecoratedBox(
              decoration: roundedBox(ws.surface, border: ws.borderStrong),
            ),
          ),
        ),
        face,
        Positioned(
          top: -WsMetrics.space3,
          right: -WsMetrics.space3,
          child: Container(
            key: const Key('carried rows'),
            constraints: const BoxConstraints(minWidth: 20),
            height: 20,
            padding: const .symmetric(horizontal: WsMetrics.space2),
            alignment: .center,
            decoration: BoxDecoration(
              color: ws.accent,
              borderRadius: .circular(10),
            ),
            child: Text(
              grouped(_picks!.count),
              style: smallStyle(ws.onAccent, WsMetrics.fwSemibold),
            ),
          ),
        ),
      ],
    );
  }

  Future<void> _cardMenu(
    BridgeRow row,
    _Cell cell,
    String card,
    Offset at,
  ) async {
    final (picks, data) = (_picks, widget.data.of(row));
    final chosen = await showContextMenu<VoidCallback>(
      context,
      at,
      (choose) => [
        MenuRow(
          icon: LucideIcons.maximize2,
          label: 'Open',
          onTap: () => choose(() => showRow(card)),
        ),
        MenuRow(
          icon: LucideIcons.plus,
          label: 'Open in new tab',
          onTap: () =>
              choose(() => widget.data.open(row, aside: true).ignore()),
        ),
        if (picks != null)
          MenuRow(
            icon: LucideIcons.squareCheck,
            label: 'Select',
            detail: touchFirst ? null : '⇧Space',
            checked: _pickedNow(row) ?? false,
            onTap: () => choose(() {
              focusCard(card);
              picks.toggle(_pickedAs(row), card);
            }),
          ),
        const MenuDivider(),
        moveToRow(
          () => choose(
            () => moveRows(context, data.views.state, data.block, [
              row.id,
            ]).ignore(),
          ),
        ),
        MenuRow(
          icon: LucideIcons.trash,
          label: 'Delete row',
          danger: true,
          onTap: () => choose(() => deleteRow(context, data, row).ignore()),
        ),
      ],
    );
    if (mounted) chosen?.call();
  }

  Future<List<PickedRow>> _shownRows() async {
    if (_shown == null) return const [];
    final data = widget.data;
    final rows = await data.views.state.workspace.rowsShown(
      shown: _rowsShown(),
    );
    return [for (final row in rows) (table: data.block, row: row)];
  }

  BridgeRowsShown _rowsShown() {
    final (data, tab, shown) = (widget.data, widget.tab, _shown);
    return BridgeRowsShown(
      query: query(
        .rows,
        block: data.block,
        page: data.onPage,
        view: data.view,
        sorts: tab.sorts,
        filters: tab.filters,
        search: widget.search,
      ),
      groups: groupsShown(
        tab,
        group: widget.group,
        groups: shown?.groups ?? const [],
        split: shown?.split,
        subs: [for (final lane in shown?.lanes ?? const <_Lane>[]) ?lane.sub],
      ),
    );
  }

  void _droppedPicked(_Carried carried, _Cell onto, BridgeRow? before) {
    final picks = _picks!;
    final data = widget.data;
    final state = data.views.state;
    final onCard =
        widget.tab.sorts.isEmpty &&
        before != null &&
        !picks.holds(_pickedAs(before));
    final at = onCard ? onto.rows.indexOf(before) : 0;
    final after = onto.rows
        .take(math.max(0, at))
        .where((row) => !picks.holds(_pickedAs(row)))
        .lastOrNull;
    final moves = [
      for (final (field, from, value) in [
        (widget.group, carried.from.group, onto.at.group),
        (widget.subGroup, carried.from.sub, onto.at.sub),
      ])
        if (field != null && value != null)
          BridgeRegroup(
            field: field.id,
            value: value,
            from: field.several ? from : null,
          ),
    ];
    final here = {for (final row in onto.rows) row.id};
    final stays = picks.rows.every((row) => here.contains(row.row));
    if (stays && !onCard) return;
    final names = [
      _named(widget.group!, onto.at.group),
      if ((widget.subGroup, onto.at.sub) case (final field?, final value?))
        _named(field, value),
    ].join(', ');
    unawaited(
      picks
          .act((picked) async {
            await editRows(
              context,
              state,
              BridgeRowsEdit(
                table: data.block,
                rows: [
                  BridgeRowsChange(
                    rows: [for (final row in picked.rows) row.row],
                    changes: moves,
                  ),
                ],
                placed: onCard,
                after: after?.id,
                carried: true,
              ),
              picked.shown,
              told: (rows) =>
                  ['Moved $rows', if (!stays) 'to $names'].join(' '),
            );
          })
          .then<void>(
            (_) {},
            onError: (Object error) =>
                state.report('Liquid did not move these rows: $error'),
          ),
    );
  }
}
