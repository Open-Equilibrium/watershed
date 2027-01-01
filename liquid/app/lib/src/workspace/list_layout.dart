part of 'table_block.dart';

extension _ListLayout on _TableBlockState {
  int get _titleIndex => switch (_fields.title) {
    final field? => _fields.indexOf(field),
    null => 0,
  };

  List<BridgeField> _visible(TableData data) =>
      cardFieldsOf(_tab, data.cardable, {?_grouping?.id, ?_splitting?.id});

  BridgeField? _tickField(List<BridgeField> fields) =>
      fields.where((field) => field.kind == .checkbox).firstOrNull;

  RowGroup _defaults(GroupPlace? place) =>
      (group: place?.group.value ?? emptyValue, sub: place?.sub?.group.value);

  void _startEntry(GroupPlace? place) => _update(() {
    _listEntry = _defaults(place);
    _cells.clear();
  });

  KeyEventResult _listKey(KeyEvent event) {
    final key = event.logicalKey;
    final keys = HardwareKeyboard.instance;
    if (key == .tab) return .ignored;
    if (key == .keyA && keys.isLeadPressed && _mayPick) {
      _pickAll();
      return .handled;
    }
    final row = _cells.selected?.$1;
    final lines = _rows.lines;
    final count = _rows.count ?? 0;
    final end = lines?.lineCount ?? count + 1;
    if (key == .arrowUp || key == .arrowDown) {
      final by = key == .arrowUp ? -1 : 1;
      if (keys.isShiftPressed && row != null && _mayPick) {
        if (!_picks.active) _tick(row);
        unawaited(_reach(by, far: keys.isLeadPressed));
        return .handled;
      }
      var line =
          _newSelected?.line ??
          (row == null
              ? (event is KeyRepeatEvent || by > 0 ? -1 : end)
              : lines?.lineOf(row) ?? row);
      do {
        line += by;
      } while (line >= 0 && line < end && lines?.at(line).head != null);
      if (line < 0 || line >= end) {
        final index = widget.views.indexOf(widget.view.id);
        if (!widget.fullPage && index != null) widget.views.adjacent(index, by);
      } else {
        final at = lines == null
            ? (line == count ? null : line)
            : lines.at(line).row;
        _point(
          () => _newSelected = at == null
              ? (line: line, place: lines?.placeAt(line))
              : null,
        );
        if (at == null) {
          _cells.clear();
          if (lines != null) _revealLine(line, 0);
          announce(context, 'New');
        } else if (_fields.isNotEmpty) {
          _cells.select(at, _titleIndex);
        }
      }
      return .handled;
    }
    if (key == .escape) {
      _cells.clear();
      _point(() => _newSelected = null);
      return .handled;
    }
    if (event is KeyRepeatEvent) return .ignored;
    final activate = key == .enter || key == .numpadEnter || key == .space;
    if (row == null) {
      if (activate) {
        if (_newSelected case final selected?) {
          _startEntry(selected.place);
        } else if (count > 0 && _fields.isNotEmpty) {
          _cells.select(0, _titleIndex);
        } else {
          _startEntry(
            lines == null || lines.lineCount == 0 ? null : lines.placeAt(0),
          );
        }
        return .handled;
      }
      return .ignored;
    }
    final aside = Keymap.of(context).pressed(event, .openRowInNewTab);
    final tick = _tickField(_visible(_dataNow));
    final ticking =
        tick != null && _cells.selected?.$2 == _fields.indexOf(tick);
    if (key == .arrowLeft && tick != null && !_picks.active) {
      _cells.select(row, _fields.indexOf(tick));
    } else if (key == .arrowRight) {
      _cells.select(row, _titleIndex);
    } else if (key == .f2 && !_picks.active) {
      _cells.enter(row, _titleIndex);
    } else if (activate && !aside && ticking && !_picks.active) {
      _cells.tap(row, _fields.indexOf(tick));
    } else if (activate || aside) {
      if (_rows.keyAt(row) case final id?) {
        _openRow(id, aside: aside);
      }
    } else {
      return .ignored;
    }
    return .handled;
  }

  Widget _listLayout(TableData data) => LayoutBuilder(
    builder: (context, box) {
      final lines = _rows.lines;
      final count = _rows.count ?? 0;
      final length = lines?.lineCount ?? count;
      final grouped = _grouping;
      final width = box.maxWidth;
      final fields = _visible(data);
      final tick = _tickField(fields);
      fields.remove(tick);
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          if (length == 0 && _rows.count != null)
            Text(
              _search.isEmpty && _liveFilters.isEmpty
                  ? 'No rows yet'
                  : 'No results',
              style: compactStyle(context.ws.textMuted),
            ),
          SizedBox(
            key: _rowsKey,
            height: _fixedOrShown(length) * WsMetrics.rowTable,
            child: ListView.builder(
              key: const Key('table rows'),
              controller: _down,
              itemExtent: WsMetrics.rowTable,
              itemCount: length,
              itemBuilder: (context, line) {
                final at = lines?.at(line);
                if (at?.head case final head? when grouped != null) {
                  return _groupHeader(head, grouped, data);
                }
                if (at?.footer != null) {
                  return _listNew(data, lines!.placeAt(line), line, width);
                }
                final index = at?.row ?? line;
                final row = _rows.at(index);
                if (row == null) return const SizedBox.shrink();
                return _listRow(data, fields, tick, row, index, width);
              },
            ),
          ),
          if (lines == null || length == 0) _listNew(data, null, count, width),
          if (lines?.hidden case final hidden?
              when hidden.isNotEmpty && grouped != null)
            _hiddenGroups(hidden, grouped, data, width),
        ],
      );
    },
  );

  Widget _listNew(TableData data, GroupPlace? place, int line, double width) {
    final group = _defaults(place);
    final filters = _liveFilters;
    final values = {
      ..._state.newRowValues(filters),
      if (place != null && _grouping != null) _grouping!.id: [group.group],
      if (group.sub != null && _splitting != null) _splitting!.id: [group.sub!],
    };
    final offered = data is JoinedData
        ? data.offered(values)
        : {
            _block: {
              for (final entry in values.entries)
                if (data.database.fields.byId(entry.key)?.kind case final kind?
                    when kind != .id &&
                        !kind.fromHistory &&
                        entry.value.isNotEmpty &&
                        entry.value.first.kind != .empty)
                  entry.key: entry.value.first,
            },
          };
    final entry = _listEntry;
    if (entry != null &&
        sameGroup(entry.group, group.group) &&
        sameGroup(entry.sub ?? emptyValue, group.sub ?? emptyValue) &&
        offered.isNotEmpty) {
      return NewRowEntry(
        key: _entryKey,
        data: data,
        offered: offered,
        filters: filters,
        widths: (width * .5, data is JoinedData ? width * .32 : 0),
        onClose: () => _update(() => _listEntry = null),
        onAdded: () => unawaited(_read()),
      );
    }
    void add() => _startEntry(place);
    return FocusRing(
      shown: _newSelected?.line == line && _cells.cellsFocus.hasFocus,
      shape: roundedShape,
      child: KeyedSubtree(
        key: const Key('list new'),
        child: data is JoinedData
            ? TapButton(
                focusable: false,
                onTap: offered.isEmpty ? null : add,
                child: NewRowButton(data: data, offered: offered.keys),
              )
            : _NewRow(onTap: add),
      ),
    );
  }

  String _listLabel(TableData data, int index, String title) {
    final place = _rows.lines?.groupOf(index);
    String group(BridgeField field, BridgeCell value) => groupName(
      field,
      value,
      days: data.dayFormat,
      numbers: data.numbers,
      unit: groupUnitOf(_tab),
    );
    return [
      title,
      '${index + 1} of ${_rows.count}',
      if (place != null && _grouping != null)
        group(_grouping!, place.group.value),
      if (place?.sub != null && _splitting != null)
        group(_splitting!, place!.sub!.group.value),
    ].join(', ');
  }

  Widget _listRow(
    TableData data,
    List<BridgeField> fields,
    BridgeField? tick,
    BridgeRow row,
    int index,
    double width,
  ) {
    final ws = context.ws;
    final id = _rows.keyAt(index)!;
    final own = data.of(row);
    final field = own.database.fields.title;
    final value = field == null ? null : own.shown(row, field.id);
    final title = value == null || field == null
        ? rowTitle(row, own.database)
        : titled(_heldText(field, value));
    final hovered = _listHover == id;
    final selected = _cells.selected?.$1 == index && _cells.cellsFocus.hasFocus;
    final picked = _isPicked(row);
    final ticking =
        selected &&
        tick != null &&
        _cells.selected?.$2 == _fields.indexOf(tick);
    final native = tick == null ? null : data.fieldIn(row, tick);
    final checked =
        native != null && (own.shown(row, native.id)?.checked ?? false);
    final label = _listLabel(data, index, title);
    void pick() {
      final at = _indexOf(id);
      if (!_mayPick || at == null) return;
      _newSelected = null;
      if (_fields.isNotEmpty) _cells.select(at, _titleIndex);
      _tick(at);
    }

    void open() {
      final keys = HardwareKeyboard.instance;
      if (_mayPick && (keys.isShiftPressed || _picks.active)) return pick();
      _openRow(id, aside: keys.isLeadPressed);
    }

    Widget box(String name, String action, bool value, VoidCallback? tap) =>
        Semantics(
          label: '$action, $label',
          checked: value,
          enabled: tap != null,
          onTap: tap,
          excludeSemantics: true,
          child: GestureDetector(
            key: ValueKey('$name $id'),
            behavior: .opaque,
            onTap: tap,
            child: SizedBox(
              width: 32,
              child: Center(child: CellCheckbox(checked: value)),
            ),
          ),
        );
    final room = math.max(0.0, width - 32 - (tick == null ? 8 : 32));
    final trailing = <Widget>[];
    final limit = width < 360
        ? 0
        : width < 480
        ? 1
        : (room / 2 / 92).floor();
    if (limit > 0 && data is JoinedData && data.namesTables) {
      trailing.add(TableChip(data.nameOf(row.table)));
    }
    for (final column in fields.reversed) {
      if (trailing.length >= limit) break;
      final field = data.fieldIn(row, column);
      if (field == null) continue;
      final value = own.shown(row, field.id);
      if ((value == null || value.kind == .empty) &&
          !field.kind.fromHistory &&
          field.kind != .agent &&
          field.kind != .button &&
          field.kind != .formula) {
        continue;
      }
      trailing.add(
        cellFace(context, data: own, row: row, field: field, value: value),
      );
    }
    final editing = _cells.editing && _cells.selected?.$1 == index;
    final line = MouseRegion(
      key: ValueKey('row $id'),
      onEnter: (_) => _point(() => _listHover = id),
      onExit: (_) {
        if (_listHover == id) _point(() => _listHover = null);
      },
      child: ColoredBox(
        color: picked
            ? ws.accentSubtle
            : hovered
            ? ws.subtle
            : Colors.transparent,
        child: Row(
          children: [
            if (tick != null)
              FocusRing(
                shown: ticking,
                shape: roundedShape,
                child: box(
                  'tick',
                  tick.name,
                  checked,
                  native == null || _picks.active
                      ? null
                      : () {
                          final at = _indexOf(id);
                          final field = _fields.indexWhere(
                            (f) => f.id == tick.id && f.kind == .checkbox,
                          );
                          if (at == null || field < 0 || _picks.active) return;
                          _newSelected = null;
                          _cells.tap(at, field);
                        },
                ),
              )
            else
              const SizedBox(width: 8),
            Expanded(
              child: editing && _cells.target != null
                  ? _cells.editor(context, _cells.target!.$2)
                  : FocusRing(
                      shown: selected && !ticking,
                      shape: roundedShape,
                      child: TapButton(
                        focusable: false,
                        label: 'Open $label',
                        onTap: open,
                        child: Row(
                          children: [
                            Flexible(child: OneLine(title, uiStyle(ws.text))),
                            if (row.page)
                              const Padding(
                                padding: .only(left: WsMetrics.space2),
                                child: RowPageMark(),
                              ),
                            if (row.comments > 0)
                              CommentCount(row.comments.toInt()),
                          ],
                        ),
                      ),
                    ),
            ),
            for (final face in trailing.reversed)
              SizedBox(
                width: math.min(120.0, room / 2 / trailing.length),
                child: Padding(
                  padding: const .only(left: WsMetrics.space3),
                  child: Align(alignment: .centerRight, child: face),
                ),
              ),
            if (_mayPick)
              Opacity(
                alwaysIncludeSemantics: true,
                opacity: hovered || selected || _picks.active || touchFirst
                    ? 1
                    : 0,
                child: box('pick', 'Select', picked, pick),
              )
            else
              const SizedBox(width: 32),
          ],
        ),
      ),
    );
    return _cells.picking && _cells.selected?.$1 == index
        ? PickedCell(cells: _cells, onPlaced: _placed, child: line)
        : line;
  }
}
