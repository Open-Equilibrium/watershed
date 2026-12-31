part of 'table_block.dart';

double _width(FieldKind kind) => switch (kind) {
  .text => 180,
  .number => 104,
  .select => 128,
  .date => 120,
  .checkbox => 72,
  .file => 180,
  .formula => 120,
  .button => 120,
  .link => 180,
  .agent => 240,
  .id => 104,
  .createdBy || .createdTime || .editedBy || .editedTime => 152,
};

class const _NewRow({required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return TapButton(
      onTap: onTap,
      child: Container(
        height: WsMetrics.rowTable,
        padding: const .symmetric(horizontal: 10),
        child: Row(
          children: [
            Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
            const SizedBox(width: WsMetrics.space2),
            Text('New', style: compactStyle(ws.textFaint)),
          ],
        ),
      ),
    );
  }
}

class const _ColumnMenuButton({
  required final bool shown,
  required final bool open,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => TapButton(
    key: const Key('column menu'),
    label: 'Column menu',
    expanded: open,
    onTap: onTap,
    child: SizedBox(
      width: 18,
      height: 24,
      child: Icon(
        LucideIcons.chevronDown,
        size: 12,
        color: shown ? context.ws.textMuted : const Color(0x00000000),
      ),
    ),
  );
}

const _rowSeam = 3.0;

extension _TableBlockGrid on _TableBlockState {
  BridgeMutation _totalled(String field, BridgeFieldTotal? total) {
    BridgeTab holding(BridgeFieldTotal? own) => copiedTab(
      _tab,
      totals: [
        for (final kept in _tab.totals)
          if (kept.field != field) kept,
        ?own,
      ],
    );
    final ended = BridgeFieldTotal(field: field, total: .count);
    return _tabWrite(
      .setTab,
      tabs: [holding(total == null ? ended : null), holding(total)],
    );
  }

  void _setTotal(BridgeField field, BridgeTotal? total) => _setQuery(
    _totalled(
      field.id,
      total == null ? null : BridgeFieldTotal(field: field.id, total: total),
    ),
  );

  Future<void> _setFormulaTotal(BridgeField field, String formula) => _write(
    _totalled(
      field.id,
      formula.isEmpty
          ? null
          : BridgeFieldTotal(
              field: field.id,
              total: .formula,
              formula: formula,
            ),
    ),
  );

  List<String?> _footerNames(String formula) {
    final fields = _database?.fields ?? const <BridgeField>[];
    return tokenNames(
      formula,
      (ids, _) => ids.length == 1 ? fields.byId(ids.single)?.name : null,
    );
  }

  List<Suggestion> _footerSuggestions() {
    final fields = _database?.fields ?? const <BridgeField>[];
    return [
      for (final other in fields)
        suggestReference(other.name, 'Field', '{${other.id}}'),
      for (final name in formulaFunctions) Suggestion(name, 'Function'),
    ];
  }

  Widget _subtotal(BridgeField field, BridgeGroup group, NumberFormat numbers) {
    final set = _tab.totals
        .where((total) => total.field == field.id)
        .firstOrNull;
    if (set == null) return const SizedBox.shrink();
    final value = group.totals
        .where((total) => total.field == field.id)
        .firstOrNull;
    return Align(
      alignment: .centerRight,
      child: _totalText(field, set.total, value, numbers),
    );
  }

  Widget _totalText(
    BridgeField field,
    BridgeTotal total,
    BridgeComputed? value,
    NumberFormat numbers,
  ) => Text.rich(
    TextSpan(
      children: [
        TextSpan(
          text: '${totalName(total)} ',
          style: smallStyle(context.ws.textFaint),
        ),
        TextSpan(
          text: totalText(
            field,
            total,
            value,
            numbers,
            mixesCurrencies: _joinedNow?.mixesCurrencies(field.id) ?? false,
          ),
          style: TextStyle(
            fontSize: WsMetrics.fsCompact,
            color: context.ws.text,
            fontFeatures: const [.tabularFigures()],
          ),
        ),
      ],
    ),
    maxLines: 1,
    overflow: .ellipsis,
  );

  Widget _totalFormula(BridgeField field, VoidCallback onDone) {
    final set = _tab.totals.where((total) => total.field == field.id);
    final formula = set.firstOrNull?.formula ?? '';
    return FormulaField(
      key: ValueKey('footer formula ${field.id}'),
      formula: formula,
      names: _footerNames(formula),
      known: _footerSuggestions,
      onCommit: (text) => _setFormulaTotal(field, text),
      onDone: onDone,
      always: true,
    );
  }

  Widget _totalCell(BridgeField field, NumberFormat numbers) {
    final ws = context.ws;
    final set = _tab.totals
        .where((total) => total.field == field.id)
        .firstOrNull;
    if (!calculable(field)) return const SizedBox.shrink();
    final value = _rows.totals[field.id];
    final menu = _totalMenus.putIfAbsent(field.id, OverlayPortalController.new);
    final faint = smallStyle(ws.textFaint);
    if (_formulaTotal == field.id) {
      return _totalFormula(field, () => _update(() => _formulaTotal = null));
    }
    return AnchoredMenu(
      opener: true,
      controller: menu,
      onTapOutside: (_) => menu.hide(),
      menu: (_) => TotalMenu(
        numeric: numericField(field),
        formula: !_overTables,
        chosen: set?.total,
        onPick: (total) {
          menu.hide();
          if (total == .formula) {
            _update(() => _formulaTotal = field.id);
          } else {
            _setTotal(field, total);
          }
        },
      ),
      child: TapButton(
        key: ValueKey('total ${field.id}'),
        label: 'Total of ${titled(field.name)}',
        onTap: () => _update(menu.toggle),
        child: Align(
          alignment: .centerRight,
          child: set == null
              ? Opacity(
                  opacity: _footerHovered || touchFirst ? 1 : 0,
                  child: OneLine('Calculate', faint),
                )
              : _totalText(field, set.total, value, numbers),
        ),
      ),
    );
  }

  CellPlace? _fileCellAt(Offset global) {
    final place = _cellAt(global);
    if (place == null) return null;
    final shown = _rows.at(place.$1);
    final native = shown == null
        ? null
        : _nativeField(shown, _fields[place.$2]);
    return native?.kind == .file ? place : null;
  }

  void _silently(VoidCallback move) {
    _scrollingItself = true;
    move();
    _scrollingItself = false;
  }

  void _toTop() {
    if (_down.hasClients) _silently(() => _down.jumpTo(0));
  }

  void _scrolled() {
    if (_scrollingItself) return;
    _cells.closePick();
    _rowHandles.closeMenu();
  }

  void _placed(RenderObject cell) => _silently(() => cell.showOnScreen());

  void _reveal(int row, int field) => afterBuild(() {
    if (_down.hasClients) {
      final top = (_rows.lines?.lineOf(row) ?? row) * WsMetrics.rowTable;
      final view = _down.position.viewportDimension;
      if (top < _down.offset) {
        _silently(() => _down.jumpTo(top));
      } else if (top + WsMetrics.rowTable > _down.offset + view) {
        _silently(() => _down.jumpTo(top + WsMetrics.rowTable - view));
      }
    }
    if (_sideways.hasClients && field > 0 && field + 1 < _starts.length) {
      final view = _sideways.position.viewportDimension;
      final (left, right) = (_starts[field], _starts[field + 1]);
      if (left < _sideways.offset + _first) {
        _silently(() => _sideways.jumpTo(left - _first));
      } else if (right > _sideways.offset + view) {
        _silently(() => _sideways.jumpTo(right - view));
      }
    }
  });

  double get _along {
    if (!_sideways.hasClients) return 0;
    final position = _sideways.position;
    if (!position.hasContentDimensions) return position.pixels;
    final beyond = math.max(0.0, position.pixels - position.maxScrollExtent);
    final end = math.max(0.0, _starts.last - _shownWidth);
    return math.min(position.pixels, end + beyond);
  }

  Widget _hiddenGroup(
    BridgeField field,
    BridgeGroup group,
    NumberFormat numbers,
    DateFormat days,
  ) {
    final onto = (group: group.value, sub: null);
    final unit = groupUnitOf(_tab);
    return DragTarget<String>(
      onWillAcceptWithDetails: (offered) =>
          _groupRefusal(offered.data, onto) == null,
      onAcceptWithDetails: (dropped) => unawaited(
        _groupDropped(
          dropped.data,
          onto,
          unseen: groupName(
            field,
            group.value,
            days: days,
            numbers: numbers,
            unit: unit,
          ),
        ),
      ),
      builder: (context, offered, refused) => HiddenGroup(
        field: field,
        group: group,
        days: days,
        numbers: numbers,
        unit: unit,
        tooltip: 'Show group',
        onShow: () => _setHidden(field, group.value, false),
        over: offered.isNotEmpty,
        refused: switch (refused.firstOrNull) {
          final String row => _groupRefusal(row, onto),
          _ => null,
        },
      ),
    );
  }

  Widget _grid(
    TableData data,
    List<BridgeField> fields,
    double width, {
    required bool footer,
    required String counted,
  }) {
    final ws = context.ws;
    final (numbers, days) = (data.numbers, data.dayFormat);
    final titleAt = math.max(
      0,
      fields.indexWhere((field) => field.kind != .id),
    );
    final widths = [
      for (final field in fields)
        field.kind == .date && _rows.timed.contains(field.id)
            ? 232.0
            : _width(field.kind),
      _addWidth,
    ];
    widths[titleAt] = 0;
    final others = widths.fold(0.0, (sum, width) => sum + width);
    widths[titleAt] = math.max(_firstWidth, width - others);
    final first = widths.first;
    final starts = [0.0];
    for (final width in widths) {
      starts.add(starts.last + width);
    }
    _starts = starts;
    _first = first;
    _shownWidth = width;
    final count = _rows.count ?? 0;
    final lines = _rows.lines;
    final grouped = _grouping;
    Widget content(
      BridgeField field,
      BridgeCell? cell,
      List<PendingUpload> uploading,
      Map<String, BridgeOption> options, [
      BridgeRow? row,
    ]) => CellView(
      row: row,
      cell: cell,
      kind: field.kind,
      options: options,
      numbers: numbers,
      days: days,
      uploading: uploading,
      format: field.format,
      address: field.address,
      onLink: switch (field.link) {
        final table? => (row) => unawaited(_state.openRow(table, row)),
        null => null,
      },
      moved: movedLinks(_state, field),
    );

    Widget line({
      required double height,
      required Color? color,
      required Widget Function(int index) cell,
      Color? Function(int index)? fill,
      WidgetBuilder? Function(int index)? explained,
      Decoration? Function(int index)? mark,
      void Function(int index)? onTap,
      void Function(int index)? onMenu,
      void Function(int index, Offset at)? onCellMenu,
      void Function(int index)? onHold,
      Widget Function(int index, Widget cell)? over,
      Key? Function(int index)? keyOf,
      String Function(int index)? named,
      bool Function(int index)? checks,
      bool Function(int index)? chosen,
      bool Function(int index)? editing,
      bool Function(int index)? picking,
      bool Function(int index)? menu,
      LayerLink? handle,
    }) => ListenableBuilder(
      listenable: _sideways,
      builder: (context, _) {
        final offset = _along;
        Widget plain(int index) {
          final box = Container(
            key: keyOf?.call(index),
            width: widths[index],
            height: height,
            padding: const .symmetric(horizontal: 10),
            foregroundDecoration: mark?.call(index),
            decoration: BoxDecoration(
              color: fill?.call(index) ?? color,
              border: index > 0
                  ? Border(left: BorderSide(color: ws.border))
                  : null,
              boxShadow: index == 0 && offset > 0
                  ? [
                      BoxShadow(
                        color: ws.scrim,
                        blurRadius: 6,
                        offset: Offset(4, 0),
                        spreadRadius: -4,
                      ),
                    ]
                  : null,
            ),
            child: cell(index),
          );
          if (onTap == null) return box;
          final tapped = TapButton(
            excludeFromSemantics: index >= fields.length,
            button: !(checks?.call(index) ?? false),
            label: named?.call(index),
            selected: index < fields.length ? chosen?.call(index) : null,
            onTap: () => onTap(index),
            onSecondaryTap: onMenu == null ? null : () => onMenu(index),
            onSecondaryTapUp: onCellMenu == null
                ? null
                : (details) => onCellMenu(index, details.globalPosition),
            onLongPress: switch (onMenu ?? onHold) {
              final held? => () => held(index),
              null => null,
            },
            child: box,
          );
          if (explained?.call(index) case final why?) {
            return AnchoredMenu(
              width: MissingFieldMenu.width,
              onTapOutside: (_) => _cells.closeExplained(),
              menu: why,
              child: tapped,
            );
          }
          if (menu?.call(index) ?? false) {
            return AnchoredMenu(
              onTapOutside: (_) => _fieldMenus.close(),
              menu: _fieldMenus.view,
              child: tapped,
            );
          }
          if (picking?.call(index) ?? false) {
            return PickedCell(cells: _cells, onPlaced: _placed, child: tapped);
          }
          return editing?.call(index) ?? false
              ? TextFieldTapRegion(child: tapped)
              : tapped;
        }

        Widget box(int index) => switch (over) {
          final over? => over(index, plain(index)),
          null => plain(index),
        };

        var from = 1;
        while (from < widths.length && starts[from + 1] <= offset + first) {
          from++;
        }
        var to = from;
        while (to < widths.length && starts[to] < offset + width) {
          to++;
        }
        return Stack(
          children: [
            Row(
              children: [
                SizedBox(width: starts[from], height: height),
                for (var index = from; index < to; index++) box(index),
              ],
            ),
            Positioned(
              left: offset,
              top: 0,
              bottom: 0,
              child: handle == null
                  ? box(0)
                  : CompositedTransformTarget(link: handle, child: box(0)),
            ),
          ],
        );
      },
    );

    final grid = SingleChildScrollView(
      key: const Key('table columns'),
      controller: _sideways,
      scrollDirection: .horizontal,
      child: SizedBox(
        width: starts.last,
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            _looks(
              'header',
              (width, _headerHovered),
              (context) => MouseRegion(
                onEnter: (_) => _hoverHeader(true),
                onExit: (_) => _hoverHeader(false),
                child: DecoratedBox(
                  position: .foreground,
                  decoration: ruledBox(ws),
                  child: DefaultTextStyle.merge(
                    style: compactStyle(ws.textMuted),
                    child: line(
                      height: _headerHeight,
                      color: ws.subtle,
                      onTap: (index) {
                        if (index >= fields.length) return;
                        if (fields[index].id == _naming) return;
                        _fieldMenus.close();
                        _sortBy(fields[index]);
                      },
                      onMenu: (index) {
                        if (index >= fields.length) return;
                        _fieldMenus.toggle(fields[index]);
                      },
                      menu: (index) =>
                          index < fields.length &&
                          fields[index].id == _fieldMenus.open,
                      cell: (index) => index == fields.length
                          ? AddField(onTap: () => unawaited(_addField()))
                          : fields[index].id == _naming
                          ? _NewNameField(name: _newName, focus: _newNameFocus)
                          : Row(
                              children: [
                                Icon(
                                  fields[index].id == tableColumn
                                      ? LucideIcons.table
                                      : fields[index].shown.icon,
                                  size: 14,
                                  color: ws.textFaint,
                                ),
                                const SizedBox(width: WsMetrics.space2),
                                Expanded(
                                  child: reviewedField(
                                    context,
                                    _block,
                                    fields[index].id,
                                    cellText(fields[index].name),
                                  ),
                                ),
                                if (_liveSorts
                                        .where(
                                          (sort) =>
                                              sort.field == fields[index].id,
                                        )
                                        .firstOrNull
                                    case final sort?) ...[
                                  const SizedBox(width: WsMetrics.space1),
                                  Icon(
                                    sort.descending
                                        ? LucideIcons.arrowDown
                                        : LucideIcons.arrowUp,
                                    key: const Key('column sorted'),
                                    semanticLabel: sortDirection(
                                      fields[index],
                                      sort,
                                    ),
                                    size: 12,
                                    color: ws.accent,
                                  ),
                                ],
                                _ColumnMenuButton(
                                  open: fields[index].id == _fieldMenus.open,
                                  shown:
                                      _headerHovered ||
                                      touchFirst ||
                                      fields[index].id == _fieldMenus.open,
                                  onTap: () {
                                    _fieldMenus.toggle(fields[index]);
                                  },
                                ),
                              ],
                            ),
                    ),
                  ),
                ),
              ),
            ),
            SizedBox(
              height:
                  _fixedOrShown(lines?.lineCount ?? count) * WsMetrics.rowTable,
              key: _rowsKey,
              child: CellDragArea(
                drag: _rangeDrag,
                begins: _maySelect,
                child: ListView.builder(
                  key: const Key('table rows'),
                  controller: _down,
                  itemCount: lines?.lineCount ?? count,
                  itemExtent: WsMetrics.rowTable,
                  itemBuilder: (context, shownLine) {
                    final at = lines?.at(shownLine);
                    if (at?.subtotal case final index? when grouped != null) {
                      final group = lines!.groups[index];
                      return ListenableBuilder(
                        listenable: _sideways,
                        builder: (context, _) => Padding(
                          padding: .only(left: _along),
                          child: DecoratedBox(
                            position: .foreground,
                            decoration: ruledBox(ws),
                            child: line(
                              height: WsMetrics.rowTable,
                              color: ws.subtle,
                              cell: (index) => index == fields.length
                                  ? const SizedBox.shrink()
                                  : _subtotal(fields[index], group, numbers),
                            ),
                          ),
                        ),
                      );
                    }
                    if (at?.head case final head? when grouped != null) {
                      final sub = head.sub;
                      final group = sub?.group ?? head.group;
                      final onto = (
                        group: head.group.value,
                        sub: sub?.group.value,
                      );
                      final shut = sub == null
                          ? folds(_tab.folded, group.value)
                          : folds(_tab.subFolded, group.value);
                      return ListenableBuilder(
                        listenable: _sideways,
                        builder: (context, _) => Padding(
                          padding: .only(left: _along),
                          child: DragTarget<String>(
                            onWillAcceptWithDetails: (offered) =>
                                _groupRefusal(offered.data, onto) == null,
                            onAcceptWithDetails: (dropped) =>
                                unawaited(_groupDropped(dropped.data, onto)),
                            builder: (context, _, refused) => GroupHeader(
                              note: switch (refused.firstOrNull) {
                                final String row => _groupRefusal(row, onto),
                                _ => null,
                              },
                              label: GroupLabel(
                                field: sub == null ? grouped : _splitting!,
                                value: group.value,
                                days: days,
                                numbers: numbers,
                                unit: groupUnitOf(_tab),
                              ),
                              count: head.count,
                              nested: sub != null,
                              folded: shut,
                              onHide: sub == null
                                  ? () => _setHidden(grouped, group.value, true)
                                  : null,
                              onToggle: () => sub == null
                                  ? _toggleFold(group.value)
                                  : _toggleSubFold(group.value),
                              numbers: numbers,
                            ),
                          ),
                        ),
                      );
                    }
                    final rowIndex = at?.row ?? shownLine;
                    final row = _rows.at(rowIndex);
                    final key = _rows.keyAt(rowIndex);
                    final hovered = key != null && key == _rowHandles.handleRow;
                    final picked = _isPicked(row);
                    final range = _range.range;
                    final look = (
                      row,
                      key,
                      width,
                      picked,
                      _picks.active,
                      hovered,
                      hovered && _rowHandles.handle.isShowing,
                      _cells.selected?.$1 == rowIndex
                          ? (_cells.selected, _cells.explaining)
                          : null,
                      range != null && range.meets(rowIndex)
                          ? (range, _held, _filling)
                          : null,
                    );
                    return _looks(rowIndex, look, (context) {
                      bool absent(int index) =>
                          row != null &&
                          index < fields.length &&
                          _isAbsent(row, fields[index]);
                      final shown = DecoratedBox(
                        position: .foreground,
                        decoration: ruledBox(ws),
                        child: line(
                          height: WsMetrics.rowTable,
                          color: picked
                              ? ws.accentSubtle
                              : hovered && _rowHandles.handle.isShowing
                              ? ws.hover
                              : ws.card,
                          handle: hovered ? _rowHandles.handleAnchor : null,
                          keyOf: (index) =>
                              row == null || index == fields.length
                              ? null
                              : ValueKey('cell $key ${fields[index].id}'),
                          named: (index) => index < fields.length
                              ? titled(fields[index].name)
                              : '',
                          checks: (index) =>
                              index < fields.length &&
                              fields[index].kind == .checkbox,
                          chosen: (index) =>
                              range?.holds(rowIndex, index) ?? false,
                          fill: (index) => absent(index) ? ws.recess : null,
                          explained: (index) =>
                              row != null &&
                                  _cells.explaining &&
                                  _cells.selected == (rowIndex, index) &&
                                  absent(index)
                              ? (_) => _missingField(row, fields[index])
                              : null,
                          onTap: row == null
                              ? null
                              : (index) {
                                  if (index < fields.length) {
                                    _cellTapped(rowIndex, index);
                                  }
                                },
                          onCellMenu: (index, at) {
                            if (row != null && index < fields.length) {
                              unawaited(_rangeMenu(rowIndex, index, at));
                            }
                          },
                          onHold: !touchFirst || row == null
                              ? null
                              : (index) {
                                  if (index < fields.length) {
                                    _cellHeld(rowIndex, index);
                                  }
                                },
                          over: (index, cell) =>
                              _withHandle(rowIndex, index, cell),
                          mark: (index) => _dropAt == (rowIndex, index)
                              ? BoxDecoration(
                                  color: ws.accent.withValues(alpha: 0.06),
                                  border: .all(color: ws.accent, width: 2),
                                )
                              : rowIndex == 0 &&
                                    index < fields.length &&
                                    fields[index].id == _naming
                              ? BoxDecoration(
                                  color: ws.accent.withValues(alpha: 0.06),
                                )
                              : _range.mark(context, rowIndex, index),
                          picking: (index) =>
                              _cells.picking &&
                              _cells.selected == (rowIndex, index),
                          editing: (index) =>
                              _cells.editing &&
                              _cells.selected == (rowIndex, index),
                          cell: (index) {
                            if (index == fields.length) {
                              return const SizedBox.shrink();
                            }
                            final column = fields[index];
                            if (row != null && column.id == tableColumn) {
                              return Align(
                                alignment: .centerLeft,
                                child: cellText(
                                  _joinedNow!.nameOf(row.table),
                                  style: compactStyle(ws.text),
                                ),
                              );
                            }
                            final field = row == null
                                ? column
                                : data.fieldIn(row, column);
                            if (field == null) {
                              return Semantics(
                                label:
                                    '${_joinedNow!.nameOf(row!.table)} has no '
                                    'field “${titled(column.name)}”',
                              );
                            }
                            final block = row?.table ?? _block;
                            if (_fill.covers(rowIndex, index)) {
                              return _filledCell(column, rowIndex, index);
                            }
                            if (_cells.editing &&
                                _cells.selected == (rowIndex, index) &&
                                row != null) {
                              return _cells.editor(context, field);
                            }
                            if (index == 0 && row != null) {
                              if (_heldRows[row.id] case final held?) {
                                return HeldTitle(
                                  title: switch (held.cells
                                      .where((cell) => cell.field == field.id)
                                      .firstOrNull) {
                                    final cell? => _heldText(field, cell.value),
                                    null => '',
                                  },
                                  onOpen: () => _showHeld(held),
                                );
                              }
                            }
                            if (field.kind == .button && row != null) {
                              return Align(
                                alignment: .centerLeft,
                                child: RowButton(
                                  state: _state,
                                  table: block,
                                  row: row,
                                  field: field,
                                ),
                              );
                            }
                            if (field.kind == .agent && row != null) {
                              return Align(
                                alignment: .centerLeft,
                                child: reviewedCell(
                                  context,
                                  block,
                                  row.id,
                                  field.id,
                                  AgentCell(
                                    state: _state,
                                    table: block,
                                    row: row.id,
                                    title: rowTitle(row, data.of(row).database),
                                    worker: workerOn(row),
                                    fields: data.of(row).database.fields,
                                    onRemove: () => unawaited(
                                      data
                                          .of(row)
                                          .setCell(
                                            row.id,
                                            field.id,
                                            emptyValue,
                                          ),
                                    ),
                                  ),
                                  kind: field.kind,
                                  value: cellOf(row, field.id),
                                ),
                              );
                            }
                            final shown = Align(
                              alignment: switch (column.kind) {
                                .number || .formula => .centerRight,
                                .checkbox => .center,
                                _ => .centerLeft,
                              },
                              child: row == null
                                  ? content(field, null, const [], const {})
                                  : reviewedCell(
                                      context,
                                      block,
                                      row.id,
                                      field.id,
                                      AiValue(
                                        state: _state,
                                        mark: markOn(row, field.id),
                                        child: content(
                                          field,
                                          cellOf(row, field.id),
                                          _cells.uploadsOf(
                                            rowKey(row),
                                            field.id,
                                          ),
                                          data.optionsIn(row, column),
                                          row,
                                        ),
                                      ),
                                      kind: field.kind,
                                      value: cellOf(row, field.id),
                                    ),
                            );
                            if (index != titleAt || row == null) return shown;
                            return RowTitle(
                              page: row.page,
                              comments: row.comments.toInt(),
                              onOpen:
                                  hovered && _rowHandles.handle.isShowing ||
                                      _cells.selected == (rowIndex, titleAt)
                                  ? () => _openRow(key!)
                                  : null,
                              child: shown,
                            );
                          },
                        ),
                      );
                      if (row == null || key == null) return shown;
                      return HoverRegion(
                        key: ValueKey('row $key'),
                        onHover: (hovered, region) =>
                            _rowHandles.hoverRow(key, hovered, region),
                        child: DragTarget<String>(
                          onWillAcceptWithDetails: (offered) =>
                              _rowRefusal(offered.data, rowIndex) == null,
                          onAcceptWithDetails: (dropped) =>
                              unawaited(_rowDropped(dropped.data, rowIndex)),
                          builder: (context, offered, refused) => Stack(
                            children: [
                              Semantics(
                                container: _picks.active,
                                selected: _picks.active ? picked : null,
                                child: shown,
                              ),
                              ?_tickTarget(rowIndex),
                              if (reviewedRow(
                                    context,
                                    row.table ?? _block,
                                    row.id,
                                  )
                                  case final seam?)
                                Positioned(
                                  left: _rowSeam,
                                  top: _rowSeam,
                                  right: _addWidth,
                                  bottom: _rowSeam + 1,
                                  child: seam,
                                ),
                              ?reviewRowTarget(
                                context,
                                row.table ?? _block,
                                row.id,
                              ),
                              if (refused.firstOrNull case final String dragged)
                                Positioned.fill(
                                  child: Container(
                                    color: ws.recess,
                                    alignment: .centerLeft,
                                    padding: .only(
                                      left: WsMetrics.space3 + _along,
                                    ),
                                    child: Text(
                                      _rowRefusal(dragged, rowIndex) ?? '',
                                      style: compactStyle(ws.textMuted),
                                    ),
                                  ),
                                ),
                              if (offered.isNotEmpty)
                                Positioned(
                                  left: 0,
                                  right: 0,
                                  top: 0,
                                  height: 2,
                                  child: ColoredBox(color: ws.accent),
                                ),
                            ],
                          ),
                        ),
                      );
                    });
                  },
                ),
              ),
            ),
            ListenableBuilder(
              listenable: _sideways,
              builder: (context, child) => Padding(
                padding: .only(left: _along),
                child: child,
              ),
              child: Align(
                alignment: .centerLeft,
                child: _looks(
                  'new',
                  width,
                  (_) =>
                      SizedBox(width: width, child: _newLine(fields, widths)),
                ),
              ),
            ),
            if (lines?.hidden case final hidden?
                when hidden.isNotEmpty && grouped != null)
              ListenableBuilder(
                listenable: _sideways,
                builder: (context, child) => Padding(
                  padding: .only(left: _along),
                  child: child,
                ),
                child: Align(
                  alignment: .centerLeft,
                  child: SizedBox(
                    key: const Key('hidden groups'),
                    width: width,
                    height: WsMetrics.rowTable,
                    child: ListView.separated(
                      scrollDirection: .horizontal,
                      padding: const .symmetric(horizontal: 10),
                      itemCount: hidden.length + 1,
                      separatorBuilder: (_, _) =>
                          const SizedBox(width: WsMetrics.space4),
                      itemBuilder: (context, index) => Center(
                        child: index == 0
                            ? Text('Hidden', style: compactStyle(ws.textFaint))
                            : _hiddenGroup(
                                grouped,
                                hidden[index - 1],
                                numbers,
                                days,
                              ),
                      ),
                    ),
                  ),
                ),
              ),
            if (footer)
              _looks(
                'footer',
                (width, _footerHovered),
                (_) => MouseRegion(
                  onEnter: (_) => _point(() => _footerHovered = true),
                  onExit: (_) => _point(() => _footerHovered = false),
                  child: DecoratedBox(
                    position: .foreground,
                    decoration: BoxDecoration(
                      border: Border(top: BorderSide(color: ws.border)),
                    ),
                    child: line(
                      height: _footerHeight,
                      color: ws.subtle,
                      keyOf: (index) => index < fields.length
                          ? ValueKey('footer ${fields[index].id}')
                          : null,
                      cell: (index) => index == 0
                          ? Align(
                              alignment: .centerLeft,
                              child: Text(
                                counted,
                                style: compactStyle(ws.textFaint),
                              ),
                            )
                          : index == fields.length
                          ? const SizedBox.shrink()
                          : _totalCell(fields[index], numbers),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
    return ListenableBuilder(
      listenable: _sideways,
      child: grid,
      builder: (_, child) => Stack(
        children: [
          child!,
          if (starts.last > width && _along + width < starts.last)
            Positioned(
              right: 0,
              top: 0,
              bottom: 0,
              width: WsMetrics.space5,
              child: IgnorePointer(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      colors: [ws.card.withValues(alpha: 0), ws.card],
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
