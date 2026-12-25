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
        if (!Keymap.of(context).pressed(event, .deleteRow)) return null;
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

  Future<List<PickedRow>> _rowIds([
    List<BridgeFilter> within = const [],
  ]) async {
    final (data, tab) = (widget.data, widget.tab);
    final ids = await data.views.state.workspace.rowIds(
      query: query(
        .rows,
        block: data.block,
        page: data.onPage,
        view: data.view,
        sorts: tab.sorts,
        filters: tab.filters,
        within: within,
        search: widget.search,
      ),
    );
    return [for (final id in ids) (table: id.table ?? data.block, row: id.row)];
  }

  Future<List<PickedRow>> _shownRows() async {
    final shown = _shown;
    final group = widget.group;
    if (shown == null || group == null) return const [];
    final unit = groupUnitOf(widget.tab);
    Future<Set<PickedRow>> held(
      BridgeField field,
      Iterable<BridgeGroup> groups,
    ) async => {
      for (final group in groups)
        ...await _rowIds([groupFilter(field, group.value, unit)]),
    };
    final gone = <PickedRow>{};
    Future<void> without(
      BridgeField field,
      Iterable<BridgeGroup> groups,
      bool Function(BridgeGroup group) hidden,
    ) async {
      final unseen = groups.where(hidden).toList();
      if (unseen.isEmpty) return;
      final rows = await held(field, unseen);
      gone.addAll(
        field.several
            ? rows.difference(
                await held(field, groups.where((group) => !hidden(group))),
              )
            : rows,
      );
    }

    final all = await _rowIds();
    await without(group, shown.groups, _hides);
    if (shown.split case final split?) {
      await without(split, [
        for (final lane in shown.lanes) ?lane.sub,
      ], (sub) => folds(widget.tab.subFolded, sub.value));
    }
    return [
      for (final row in all)
        if (!gone.contains(row)) row,
    ];
  }

  Future<void> _droppedPicked(
    _Carried carried,
    _Cell onto,
    BridgeRow? before,
  ) async {
    final picks = _picks!;
    final data = widget.data;
    final onCard =
        widget.tab.sorts.isEmpty &&
        before != null &&
        !picks.holds(_pickedAs(before));
    final at = onCard ? onto.rows.indexOf(before) : 0;
    final above = onto.rows
        .take(math.max(0, at))
        .where((row) => !picks.holds(_pickedAs(row)))
        .lastOrNull;
    try {
      final rows = await pickedIn(data.block, picks);
      if (!mounted || rows.isEmpty) return;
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
      final stays = rows.every(here.contains);
      if (stays && !onCard) return;
      final names = [
        _named(widget.group!, onto.at.group),
        if ((widget.subGroup, onto.at.sub) case (final field?, final value?))
          _named(field, value),
      ].join(', ');
      await editRows(
        context,
        data.views.state,
        BridgeRowsEdit(
          table: data.block,
          rows: [BridgeRowsChange(rows: rows, changes: moves)],
          placed: onCard,
          after: above?.id,
          carried: true,
        ),
        told: [
          'Moved ${counted(rows.length, 'row')}',
          if (!stays) 'to $names',
        ].join(' '),
      );
    } on Object catch (error) {
      data.views.state.report('Liquid did not move these rows: $error');
    }
  }
}
