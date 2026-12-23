part of 'table_block.dart';

double _width(BridgeFieldKind kind) => switch (kind) {
  BridgeFieldKind.text => 180,
  BridgeFieldKind.number => 104,
  BridgeFieldKind.select => 128,
  BridgeFieldKind.date => 120,
  BridgeFieldKind.checkbox => 72,
  BridgeFieldKind.file => 180,
  BridgeFieldKind.formula => 120,
  BridgeFieldKind.button => 120,
  BridgeFieldKind.link => 180,
};

class _NewRow extends StatelessWidget {
  const _NewRow({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Container(
          height: WsMetrics.rowTable,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: Row(
            children: [
              Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space2),
              Text('New', style: compactStyle(ws.textFaint)),
            ],
          ),
        ),
      ),
    );
  }
}

class _ColumnMenuButton extends StatelessWidget {
  const _ColumnMenuButton({required this.shown, required this.onTap});

  final bool shown;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: 'Column menu',
    child: GestureDetector(
      key: const Key('column menu'),
      behavior: HitTestBehavior.opaque,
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
    ),
  );
}

extension _TableBlockGrid on _TableBlockState {
  void _setTotal(BridgeField field, BridgeTotal? total) => _setQuery(
    _tabWrite(BridgeMutationKind.setTabTotal, field: field.id, total: total),
  );

  Future<void> _setFormulaTotal(BridgeField field, String formula) => _write(
    _tabWrite(
      BridgeMutationKind.setTabTotal,
      field: field.id,
      total: formula.isEmpty ? null : BridgeTotal.formula,
      text: formula,
    ),
  );

  bool _mixesCurrencies(BridgeField field, BridgeTotal total) =>
      total != BridgeTotal.empty &&
      total != BridgeTotal.filled &&
      (_joinedNow?.mixesCurrencies(field.id) ?? false);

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
        Suggestion(
          other.name,
          'Field',
          reference: Reference('{${other.id}}', other.name),
        ),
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
      alignment: Alignment.centerRight,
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
          text: switch (value) {
            null || BridgeComputed(kind: BridgeValueKind.blank)
                when _mixesCurrencies(field, total) =>
              'Several currencies',
            null => '',
            BridgeComputed(kind: BridgeValueKind.number) => fieldNumberText(
              field.format,
              numbers,
              value.number,
            ),
            _ => value.value,
          },
          style: TextStyle(
            fontSize: WsMetrics.fsCompact,
            color: context.ws.text,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ],
    ),
    maxLines: 1,
    overflow: TextOverflow.ellipsis,
  );

  Widget _totalCell(BridgeField field, NumberFormat numbers) {
    final ws = context.ws;
    final set = _tab.totals
        .where((total) => total.field == field.id)
        .firstOrNull;
    if (field.id == tableColumn) return const SizedBox.shrink();
    final value = _rows.totals[field.id];
    final menu = _totalMenus.putIfAbsent(field.id, OverlayPortalController.new);
    final numeric =
        field.kind == BridgeFieldKind.number ||
        field.kind == BridgeFieldKind.formula;
    final faint = smallStyle(ws.textFaint);
    if (_formulaTotal == field.id) {
      final formula = set?.formula ?? '';
      return FormulaField(
        key: ValueKey('footer formula ${field.id}'),
        formula: formula,
        names: _footerNames(formula),
        known: _footerSuggestions,
        onCommit: (text) => _setFormulaTotal(field, text),
        onDone: () => _update(() => _formulaTotal = null),
        always: true,
      );
    }
    return AnchoredMenu(
      controller: menu,
      onTapOutside: (_) => menu.hide(),
      menu: (_) => TotalMenu(
        numeric: numeric,
        formula: !_overTables,
        chosen: set?.total,
        onPick: (total) {
          menu.hide();
          if (total == BridgeTotal.formula) {
            _update(() => _formulaTotal = field.id);
          } else {
            _setTotal(field, total);
          }
        },
      ),
      child: GestureDetector(
        key: ValueKey('total ${field.id}'),
        behavior: HitTestBehavior.opaque,
        onTap: () => _update(menu.toggle),
        child: Align(
          alignment: Alignment.centerRight,
          child: set == null
              ? Opacity(
                  opacity: _footerHovered || touchFirst ? 1 : 0,
                  child: Text(
                    'Calculate',
                    style: faint,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                )
              : _totalText(field, set.total, value, numbers),
        ),
      ),
    );
  }

  (int, int)? _fileCellAt(Offset global) {
    final box = _rowsKey.currentContext?.findRenderObject();
    final fields = _fields;
    if (box is! RenderBox || !box.hasSize) return null;
    final local = box.globalToLocal(global);
    if (!(Offset.zero & box.size).contains(local)) return null;
    final line = ((local.dy + _down.offset) / WsMetrics.rowTable).floor();
    final row = _rows.lines == null ? line : _rows.lines!.at(line).row;
    if (row == null || row < 0 || row >= (_rows.count ?? 0)) return null;
    final offset = _sideways.hasClients ? _sideways.offset : 0.0;
    var field = 0;
    if (local.dx - offset >= _first) {
      field = _starts.lastIndexWhere((start) => start <= local.dx);
    }
    if (field < 0 || field >= fields.length) return null;
    final shown = _rows.at(row);
    final native = shown == null ? null : _nativeField(shown, fields[field]);
    return native?.kind == BridgeFieldKind.file ? (row, field) : null;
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

  Widget _grid(
    TableData data,
    List<BridgeField> fields,
    double width, {
    required bool footer,
    required String counted,
  }) {
    final ws = context.ws;
    final (numbers, days) = (data.numbers, data.dayFormat);
    final rest = [
      for (final field in fields.skip(1)) _width(field.kind),
      _addWidth,
    ];
    final others = rest.fold(0.0, (sum, width) => sum + width);
    final first = math.max(_firstWidth, width - others);
    final widths = [first, ...rest];
    final starts = [0.0];
    for (final width in widths) {
      starts.add(starts.last + width);
    }
    _starts = starts;
    _first = first;
    final count = _rows.count ?? 0;
    final lines = _rows.lines;
    final grouped = _grouping;
    Widget content(
      BridgeField field,
      BridgeCell? cell,
      List<PendingUpload> uploading,
      Map<String, BridgeOption> options,
    ) => CellView(
      cell: cell,
      kind: field.kind,
      options: options,
      numbers: numbers,
      days: days,
      uploading: uploading,
      format: field.format,
      onLink: switch (field.link) {
        final table? => (row) => unawaited(_state.openRow(table, row)),
        null => null,
      },
    );

    Widget line({
      required double height,
      required Color? color,
      required Widget Function(int index) cell,
      Color? Function(int index)? fill,
      WidgetBuilder? Function(int index)? explained,
      VoidCallback? addOutOfView,
      Decoration? Function(int index)? mark,
      void Function(int index)? onTap,
      void Function(int index)? onMenu,
      Key? Function(int index)? keyOf,
      bool Function(int index)? editing,
      bool Function(int index)? picking,
      bool Function(int index)? menu,
      LayerLink? handle,
    }) => ListenableBuilder(
      listenable: _sideways,
      builder: (context, _) {
        final offset = _sideways.hasClients ? _sideways.offset : 0.0;
        Widget box(int index) {
          final box = Container(
            key: keyOf?.call(index),
            width: widths[index],
            height: height,
            padding: const EdgeInsets.symmetric(horizontal: 10),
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
          final tapped = GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => onTap(index),
            onSecondaryTap: onMenu == null ? null : () => onMenu(index),
            onLongPress: onMenu == null ? null : () => onMenu(index),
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

        var from = 1;
        while (from < widths.length && starts[from + 1] <= offset + first) {
          from++;
        }
        var to = from;
        while (to < widths.length && starts[to] < offset + width) {
          to++;
        }
        if (to < widths.length) addOutOfView?.call();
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

    return SingleChildScrollView(
      key: const Key('table columns'),
      controller: _sideways,
      scrollDirection: Axis.horizontal,
      child: SizedBox(
        width: first + others,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            MouseRegion(
              onEnter: (_) => _update(() => _headerHovered = true),
              onExit: (_) => _update(() => _headerHovered = false),
              child: DecoratedBox(
                position: DecorationPosition.foreground,
                decoration: ruledBox(ws),
                child: DefaultTextStyle.merge(
                  style: compactStyle(ws.textMuted),
                  child: line(
                    height: _headerHeight,
                    color: ws.subtle,
                    addOutOfView: _panelOutOfView,
                    onTap: (index) {
                      if (index >= fields.length) return;
                      _fieldMenus.close();
                      _sortBy(fields[index]);
                    },
                    onMenu: (index) {
                      if (index >= fields.length) return;
                      if (_panel.isShowing) _panel.hide();
                      _fieldMenus.toggle(fields[index]);
                    },
                    menu: (index) =>
                        index < fields.length &&
                        fields[index].id == _fieldMenus.open,
                    cell: (index) => index == fields.length
                        ? AddField(
                            key: _plusKey,
                            plus: _plus,
                            panel: _panel,
                            onTap: _togglePanel,
                          )
                        : Row(
                            children: [
                              Icon(
                                fields[index].id == tableColumn
                                    ? LucideIcons.table
                                    : fieldKindIcon(fields[index].kind),
                                size: 14,
                                color: ws.textFaint,
                              ),
                              const SizedBox(width: WsMetrics.space2),
                              Expanded(child: cellText(fields[index].name)),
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
                                  size: 12,
                                  color: ws.accent,
                                ),
                              ],
                              _ColumnMenuButton(
                                shown:
                                    _headerHovered ||
                                    touchFirst ||
                                    fields[index].id == _fieldMenus.open,
                                onTap: () {
                                  if (_panel.isShowing) _panel.hide();
                                  _fieldMenus.toggle(fields[index]);
                                },
                              ),
                            ],
                          ),
                  ),
                ),
              ),
            ),
            SizedBox(
              height:
                  _fixedOrShown(lines?.lineCount ?? count) * WsMetrics.rowTable,
              key: _rowsKey,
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
                        padding: EdgeInsets.only(
                          left: _sideways.hasClients ? _sideways.offset : 0,
                        ),
                        child: DecoratedBox(
                          position: DecorationPosition.foreground,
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
                  if (at?.group case final index? when grouped != null) {
                    final group = lines!.groups[index];
                    return ListenableBuilder(
                      listenable: _sideways,
                      builder: (context, _) => Padding(
                        padding: EdgeInsets.only(
                          left: _sideways.hasClients ? _sideways.offset : 0,
                        ),
                        child: DragTarget<String>(
                          onWillAcceptWithDetails: (offered) =>
                              _groupRefusal(offered.data, group.value) == null,
                          onAcceptWithDetails: (dropped) => unawaited(
                            _groupDropped(dropped.data, group.value),
                          ),
                          builder: (context, _, refused) => GroupHeader(
                            note: switch (refused.firstOrNull) {
                              final String row => _groupRefusal(
                                row,
                                group.value,
                              ),
                              _ => null,
                            },
                            label: GroupLabel(
                              field: grouped,
                              value: group.value,
                              days: days,
                              numbers: numbers,
                              unit: groupUnitOf(_tab),
                            ),
                            count: group.count,
                            folded: folds(_tab, group.value),
                            onToggle: () => _toggleFold(group.value),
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
                  bool absent(int index) =>
                      row != null &&
                      index < fields.length &&
                      _isAbsent(row, fields[index]);
                  final shown = DecoratedBox(
                    position: DecorationPosition.foreground,
                    decoration: ruledBox(ws),
                    child: line(
                      height: WsMetrics.rowTable,
                      color: hovered && _rowHandles.handle.isShowing
                          ? ws.hover
                          : ws.card,
                      handle: hovered ? _rowHandles.handleAnchor : null,
                      keyOf: (index) => row == null || index == fields.length
                          ? null
                          : ValueKey('cell $key ${fields[index].id}'),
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
                                _cells.tap(rowIndex, index);
                              }
                            },
                      mark: (index) => _dropAt == (rowIndex, index)
                          ? BoxDecoration(
                              color: ws.accent.withValues(alpha: 0.06),
                              border: Border.all(color: ws.accent, width: 2),
                            )
                          : _cells.mark(context, rowIndex, index),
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
                            alignment: Alignment.centerLeft,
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
                        if (_cells.editing &&
                            _cells.selected == (rowIndex, index) &&
                            row != null) {
                          return _cells.editor(context, field);
                        }
                        if (field.kind == BridgeFieldKind.button &&
                            row != null) {
                          return Align(
                            alignment: Alignment.centerLeft,
                            child: CellButton(
                              label: field.name,
                              onPressed: () => unawaited(
                                _state.press(block, row.id, field.id),
                              ),
                            ),
                          );
                        }
                        final shown = Align(
                          alignment: switch (column.kind) {
                            BridgeFieldKind.number ||
                            BridgeFieldKind.formula => Alignment.centerRight,
                            BridgeFieldKind.checkbox => Alignment.center,
                            _ => Alignment.centerLeft,
                          },
                          child: row == null
                              ? content(field, null, const [], const {})
                              : reviewedCell(
                                  context,
                                  block,
                                  row.id,
                                  field.id,
                                  content(
                                    field,
                                    cellOf(row, field.id),
                                    _cells.uploadsOf(rowKey(row), field.id),
                                    data.optionsIn(row, column),
                                  ),
                                ),
                        );
                        if (index > 0 || row == null) return shown;
                        return RowTitle(
                          page: row.page,
                          onOpen:
                              hovered && _rowHandles.handle.isShowing ||
                                  _cells.selected == (rowIndex, 0)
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
                          shown,
                          ?reviewRowTarget(
                            context,
                            row.table ?? _block,
                            row.id,
                          ),
                          if (refused.firstOrNull case final String dragged)
                            Positioned.fill(
                              child: Container(
                                color: ws.recess,
                                alignment: Alignment.centerLeft,
                                padding: EdgeInsets.only(
                                  left:
                                      WsMetrics.space3 +
                                      (_sideways.hasClients
                                          ? _sideways.offset
                                          : 0),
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
                },
              ),
            ),
            ListenableBuilder(
              listenable: _sideways,
              builder: (context, child) => Padding(
                padding: EdgeInsets.only(
                  left: _sideways.hasClients ? _sideways.offset : 0,
                ),
                child: child,
              ),
              child: Align(
                alignment: Alignment.centerLeft,
                child: SizedBox(width: width, child: _newLine(fields, widths)),
              ),
            ),
            if (footer)
              MouseRegion(
                onEnter: (_) => _update(() => _footerHovered = true),
                onExit: (_) => _update(() => _footerHovered = false),
                child: DecoratedBox(
                  position: DecorationPosition.foreground,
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
                            alignment: Alignment.centerLeft,
                            child: Text(
                              counted,
                              style: compactStyle(ws.textFaint),
                            ),
                          )
                        : index == fields.length ||
                              fields[index].kind == BridgeFieldKind.button
                        ? const SizedBox.shrink()
                        : _totalCell(fields[index], numbers),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
