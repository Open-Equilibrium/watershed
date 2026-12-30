import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import 'address_view.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../format.dart';
import 'agent_cell.dart';
import 'ai_value.dart';
import 'agent_review.dart';
import '../menu.dart';
import '../text.dart';
import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/local_model.dart';
import '../rust/api/joined.dart';
import '../rust/api/several_rows.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/paste_keys.dart';
import '../rust/api/replica.dart' show LiquidWorkspace;
import '../rust/api/workspace.dart';
import '../rust/api/table_files.dart' show BridgeNamedRange;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../kept_looks.dart';
import '../rust/third_party/liquid_core.dart';
import 'cell_fill.dart';
import 'cell_values.dart';
import 'choice_anchor.dart';
import 'confirm_danger.dart';
import 'block_handle.dart';
import 'block_title_field.dart';
import 'board_layout.dart';
import 'calendar_layout.dart';
import 'field_menu.dart';
import 'field_panel.dart';
import 'formula_field.dart';
import 'formula_text.dart';
import 'held_row.dart';
import 'import_files.dart';
import 'joined_data.dart';
import 'joined_dialogs.dart';
import 'joined_menus.dart';
import 'move_rows.dart';
import 'moved_rows.dart' show movedLinks;
import 'new_row_entry.dart';
import 'link_cells.dart';
import 'lookup.dart';
import 'media_block.dart';
import 'page_icon.dart';
import 'row_id.dart';
import 'row_menu.dart';
import 'row_picks.dart';
import 'row_picks_bar.dart';
import 'page_rect.dart';
import 'link_menu.dart';
import 'row_delete.dart';
import 'row_page_mark.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'table_export_dialog.dart';
import 'table_query.dart';
import 'table_range.dart';
import 'table_groups.dart';
import 'table_model_line.dart';
import 'table_selection.dart';
import 'table_rows.dart';
import 'table_tabs.dart';
import 'roles.dart' show ProtectedMark;
import 'table_view_parts.dart';
import 'total_menu.dart';
import 'follow.dart';
import 'page_block.dart';
import 'page_template.dart';
import 'page_views.dart';
import 'several_values.dart';
import 'values_menu.dart';
import 'paste.dart';
import 'paste_questions.dart';
import 'pending_setup.dart';
import 'region.dart';
import 'reread.dart';
import 'same_content.dart';
import 'workspace_state.dart';

part 'table_block_data.dart';
part 'table_block_tabs.dart';
part 'table_block_query.dart';
part 'table_block_layouts.dart';
part 'table_block_grid.dart';
part 'table_block_edits.dart';
part 'table_block_joined.dart';
part 'table_block_fill.dart';
part 'table_block_new_field.dart';
part 'table_block_range.dart';
part 'table_block_picks.dart';
part 'table_block_title.dart';

const _headerHeight = 32.0;
const _footerHeight = 30.0;

const _firstWidth = 200.0;

const _addWidth = 40.0;

class const TableBlock({
  super.key,
  required super.views,
  required super.view,
  final bool fullPage = false,
  final String? row,
  final int? rowReveal,
}) extends PageBlock {
  @override
  State<TableBlock> createState() => _TableBlockState();
}

class _TableBlockState()
    extends NamedBlockState<TableBlock>
    implements CellDrop {
  this : super('View title');

  BridgeDatabase? _database;
  final _joinedTables = ValueNotifier<BridgeJoinedTables?>(null);
  BridgeJoinedTables? get _joined => _joinedTables.value;
  JoinedData? _joinedData;
  bool get _overTables => widget.view.tables.isNotEmpty;

  bool get _tableDeleted =>
      _read1 &&
      _database == null &&
      !_state.tables.value.any(
        (table) => table.id == _block || widget.view.tables.contains(table.id),
      );
  bool _entering = false;

  List<BridgeField> get _fields =>
      _joined?.shownFields ?? _database?.fields ?? const [];
  late final _rows = TableRows(
    state: _state,
    block: _block,
    page: _table.onPage,
    setup: () => _rowsSetup,
    report: _report,
    view: _overTables ? widget.view.id : null,
  );
  final _totalMenus = <String, OverlayPortalController>{};
  var _footerHovered = false;
  String? _formulaTotal;

  int _revision = 0;

  Map<String, BridgeHeldRow> _heldRows = const {};

  var _month = _thisMonth();

  final _sideways = ScrollController();
  final _down = ScrollController();

  String? _naming;
  final _newName = TextEditingController();
  late final List<VoidCallback> _finished;
  late final _newNameFocus = FocusNode(
    debugLabel: 'New field name',
    onKeyEvent: _newNameKey,
  )..addListener(_newNameFocused);
  _FoundNote? _foundNote;

  var _rowAdded = false;
  int _rowsWriting = 0;
  int _readsAtRowAdd = 0;

  String? _fieldAdded;

  int _readsAtFieldAdd = 0;

  late final CellSelection _cells = CellSelection(
    rowAt: _rows.at,
    rowNamed: _rowNamed,
    rowCount: () => _rows.count ?? 0,
    fields: () => _fields,
    write: _setCell,
    typeFound: _typeFound,
    reveal: _reveal,
    leave: _leave,
    report: (problem) => scheduleMicrotask(() => _state.report(problem)),
    addOption: _addOption,
    attach: (sources, progress) => attachAll(_state, sources, progress),
    save: (file) => saveCopy(_state, file),
    pressed: (event, command) => Keymap.of(context).pressed(event, command),
    insertBelow: (row) => unawaited(_insertRow(row)),
    removeRow: (row) => unawaited(_removeRow(row)),
    openRow: _openRow,
    openAgent: (row) => openRowAgent(_state, row.table ?? _block, row),
    linkMenu: (field, row, done) => LinkMenu(
      key: ValueKey('link menu ${field.id}'),
      data: _data(_database!, _cells.numbers, _cells.days).of(row),
      field: field,
      row: row,
      done: done,
    ),
    valuesMenu: (field, row, cells) => ValuesMenu(
      key: ValueKey('values menu ${field.id}'),
      data: _data(_database!, cells.numbers, cells.days).of(row),
      field: field,
      row: row,
      text: cells.pickText,
      onClose: cells.closePick,
      onTab: cells.tabFromPick,
      onKeys: (keys) => cells.pickKeys = keys,
    ),
    keyAt: _rows.keyAt,
    fieldIn: _nativeField,
    absent: _isAbsent,
  )..addListener(_cellsChanged);

  late final _range = RangeSelection(cells: _cells, load: _rows.load)
    ..addListener(_rangeChanged);

  late final _fill = CellFill(
    read: (rows) => _fillFrom(_fillSource!, rows),
    shown: (fill, start, limit) => _state.workspace.fillShown(
      fill: fill,
      region: _region,
      start: start,
      limit: limit,
    ),
    text: _filledText,
    write: (rows) {
      final (:picked, :ids) = _fillSource!;
      unawaited(_fillRows(picked, rows, ids: ids));
    },
  )..addListener(_fillChanged);

  late final _grip = CellDrag(eager: true)
    ..follow(() => _held && !_filling ? _cornerDrag : _fillDrag);

  final _fillTipShown = OverlayPortalController();
  _FillSource? _fillSource;
  _FillOffer? _fillOffer;

  late final _summary = Reread(_summarize);
  bool _summed = false;
  Timer? _announcing;

  ValueChanged<Offset>? _dragged;
  Offset? _dragAt;
  List<EdgeDraggingAutoScroller>? _scrollers;

  bool _held = false;
  bool _filling = false;

  final _rowsKey = GlobalKey(debugLabel: 'Table rows');

  (int, int)? _dropAt;

  @override
  bool hover(Offset global) {
    final at = _fileCellAt(global);
    if (at != _dropAt) setState(() => _dropAt = at);
    return at != null;
  }

  @override
  void leave() {
    if (_dropAt != null) setState(() => _dropAt = null);
  }

  @override
  Future<void> drop(List<MediaSource> sources, Offset global) async {
    final at = _fileCellAt(global);
    leave();
    if (at case (final row, final field)) {
      await _cells.addFiles(row, field, sources);
    }
  }

  List<double> _starts = const [0];
  double _first = 0;
  double _shownWidth = 0;

  var _toLastRow = false;
  var _toLastField = false;
  StreamSubscription<BridgeChange>? _followed;
  late final _followedTables = FollowedSources(
    _state,
    changed: () => unawaited(_read()),
    failed: _report,
  );

  String _search = '';
  bool _searching = false;
  final _searchText = TextEditingController();
  final _searchFocus = FocusNode(debugLabel: 'Table search');
  Timer? _searchSettle;

  List<BridgeSort> _pageSorts = const [];

  bool _read1 = false;

  bool _hovered = false;
  bool _headerHovered = false;

  late final _picks = RowPicks(
    table: PickSource(rows: _listedRows, shown: _rowsShown),
    page: widget.views.picks,
  )..addListener(_picksChanged);
  final _margin = OverlayPortalController();
  final _marginAnchor = LayerLink();
  bool _marginHovered = false;
  int? _reaching;
  int _rowReads = 0;

  StreamSubscription<String>? _settled;

  int _reads = 0;
  Future<void> _lastRead = Future.value();

  String? _tabId;
  late BridgeTab _shownTab;

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;
  String get _block => widget.view.block;
  TableWriter get _table => TableWriter(widget.views, _block);

  final _looks = KeptLooks<Object>();

  @override
  void setState(VoidCallback change) {
    _looks.clear();
    super.setState(change);
  }

  void _update(VoidCallback change) => setState(change);

  void _point(VoidCallback change) => super.setState(change);

  void _cellsChanged() => _cells.movedOnly ? _follow(_point) : _changed();

  void _changed() => _follow(_update);

  void _follow(void Function(VoidCallback change) redraw) {
    if (!mounted) return;
    _cells
      ..relocate(_indexOf)
      ..read(_indexOf);
    _range.relocate(_indexOf);
    _findPendingRow();
    _rowHandles.read();
    if (_rows.reads != _rowReads) {
      _rowReads = _rows.reads;
      if (_showsTable) unawaited(_picks.recheck());
    }
    redraw(() {});
  }

  void _moved() {
    if (_scrollingItself) return;
    _fieldMenus.close();
    _rowHandles.closeMenu();
    _cells.closePick();
  }

  @override
  void finishName() {
    super.finishName();
    if (widget.views.pending(widget.view.id) == 0) name.show(widget.view.title);
  }

  void _takeCaret() {
    final caret = widget.views.caret.value;
    if (caret == null || caret.view != widget.view.id) return;
    widget.views.caret.value = null;
    nameFocus.requestFocus();
  }

  ({String row, bool Function()? stays})? _pending;

  void _forgetRow() => _pending = null;

  String? _broughtRow;

  void _findPendingRow() {
    final pending = _pending;
    if (pending == null || _rows.count == null) return;
    final row = pending.row;
    if (_rows.indexWhere((shown) => rowKey(shown) == row) case final at?) {
      _pending = null;
      if (pending.stays case final stays?) {
        if (stays()) _cells.enter(at, 0);
        return;
      }
      _cells.select(at, 0);
      _cells.cellsFocus.requestFocus();
    } else if (_broughtRow != row) {
      _broughtRow = row;
      unawaited(_bringRow(row));
    }
  }

  Future<void> _bringRow(String row) async {
    int? at;
    try {
      at = await _rows.find((shown) => rowKey(shown) == row);
      if (at != null) await _rows.load(at);
    } on Object catch (error) {
      _report(error);
    }
    if (_broughtRow == row) _broughtRow = null;
    if (at == null && _pending?.row == row) _pending = null;
  }

  void _lookUpRow() {
    final row =
        widget.row ??
        (_shownTab.layout == .table ? _state.returnsTo(_page, _block) : null);
    if (row == null) return;
    _pending = (row: row, stays: null);
    afterBuild(_findPendingRow);
  }

  @override
  void initState() {
    super.initState();
    _shownTab = _tab;
    _cells.rangeKeys = _rangeKey;
    _rows.addListener(_changed);
    _lookUpRow();
    widget.views.cellDrops[widget.view.id] = this;
    widget.views.blockRows[widget.view.id] = _viewRows;
    _sideways
      ..addListener(_closeFieldMenu)
      ..addListener(_scrolled);
    _down.addListener(_scrolled);
    _finished = [
      _state.finishing.add(_cells.finish),
      _state.finishing.add(_fieldMenus.renameTyped),
      _state.finishing.add(_endNaming),
    ];
    _state.pendingPlacementsDropped.addListener(_forgetRow);
    _settled = widget.views.settled
        .where((settled) => settled == _block)
        .listen((_) => unawaited(_read()));
    widget.views.caret.addListener(_takeCaret);
    afterBuild(_takeCaret);
    unawaited(_recall());
    _followed = follow(
      _state.workspace,
      _overTables
          ? BridgeResource(kind: .views, page: _page)
          : BridgeResource(kind: .table, block: _block),
    ).listen((_) => unawaited(_read()), onError: _report);
  }

  @override
  void didUpdateWidget(TableBlock oldWidget) {
    super.didUpdateWidget(oldWidget);
    _looks.clear();
    if (widget.rowReveal != oldWidget.rowReveal) _lookUpRow();
    _compareShown();
  }

  ScrollPosition? _pageScroll;
  Size? _window;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _looks.clear();
    final window = MediaQuery.sizeOf(context);
    if (_window != null && window != _window) {
      afterBuild(_moved);
    }
    _window = window;
    final scroll = Scrollable.maybeOf(context)?.position;
    if (scroll == _pageScroll) return;
    _pageScroll?.removeListener(_moved);
    _pageScroll = scroll?..addListener(_moved);
  }

  @override
  void dispose() {
    if (widget.views.cellDrops[widget.view.id] == this) {
      widget.views.cellDrops.remove(widget.view.id);
      widget.views.blockRows.remove(widget.view.id);
    }
    _pageScroll?.removeListener(_moved);
    unawaited(_followed?.cancel());
    if (_overTables) _followedTables.dispose();
    _joinedTables.dispose();
    unawaited(_settled?.cancel());
    widget.views.caret.removeListener(_takeCaret);
    _state.pendingPlacementsDropped.removeListener(_forgetRow);
    _rows.dispose();
    _sideways.dispose();
    _down.dispose();
    _searchSettle?.cancel();
    _searchText.dispose();
    _searchFocus.dispose();
    _fieldMenus.renameTyped();
    _endNaming();
    _newName.dispose();
    _newNameFocus.dispose();
    _fieldMenus.dispose();
    _rowHandles.dispose();
    _picks.dispose();
    _announcing?.cancel();
    _grip.dispose();
    _dragEnded();
    if (_summed) {
      final state = _state;
      scheduleMicrotask(() => state.showSelected(null));
    }
    _summed = false;
    _fill.dispose();
    _range
      ..removeListener(_rangeChanged)
      ..dispose();
    _cells.removeListener(_cellsChanged);
    _cells.finish();
    for (final finished in _finished) {
      finished();
    }
    _cells.dispose();
    super.dispose();
  }

  var _scrollingItself = false;

  late final _rowHandles = RowHandles(
    indexOf: _indexOf,
    idAt: (index) async =>
        await _rows.load(index) == null ? null : _rows.keyAt(index),
    insert: _insertRow,
    move: _moveRow,
    remove: _removeRow,
    open: _openRow,
    select: _selectRow,
    box: _handleBox,
  )..addListener(_rowPointed);

  final _linkedFields = <String, List<Suggestion>>{};

  late final _fieldMenus = FieldMenus(
    select: _selectColumn,
    ids: _newId,
    custom: _overTables ? _columnMenu : null,
    linked: (field) => _linkedFields[field] ?? const [],
    fieldOf: (id) => _database?.fields.byId(id),
    fields: () => _database?.fields ?? const [],
    table: () => (_block, _database?.name ?? ''),
    formula: (field, formula) => _writeField(
      _table.change(.setFieldFormula, field: field, text: formula),
    ),
    rename: (field, name) => unawaited(
      _writeField(
        _overTables
            ? _viewChange(.nameColumn, column: field, text: name)
            : _table.change(.renameField, field: field, text: name),
      ),
    ),
    kind: (field, kind) => unawaited(_chooseKind(field, kind)),
    several: (field, several) => unawaited(_setSeveral(field, several)),
    format: (field, format) => unawaited(
      _writeField(_table.change(.setFieldFormat, field: field, format: format)),
    ),
    option: (field, option, name, color) => unawaited(
      _writeField(
        _table.change(
          .setOption,
          field: field,
          option: option,
          text: name,
          color: color,
        ),
      ),
    ),
    prefix: (field, prefix) =>
        _table.ask(_table.change(.setPrefix, field: field, prefix: prefix)),
    remove: (field) => _writeField(_table.change(.removeField, field: field)),
    confirm: (field) => confirmDeleteField(context, field, _rows.allRows),
    removeOption: (field, option) async {
      if (!await confirmRemoveOption(context, option)) return;
      await _writeField(
        _table.change(.removeOption, field: field, option: option.id),
      );
    },
  )..addListener(_menusChanged);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final database = _database;
    final numberFormat = NumberFormat.decimalPattern(numbersLocale(context));
    _cells.numbers = numberFormat;
    final days = daysLocale(context);
    _cells.days = days;
    final count = _rows.count ?? 0;
    final lineCount = _rows.lines?.lineCount ?? count;
    final held = _rows.lines?.total ?? count;
    final sorts = _liveSorts;
    final filters = _liveFilters;
    final data = database == null ? null : _data(database, numberFormat, days);
    final fields = _fields;
    if (_toLastRow || _toLastField) {
      final (down, sideways) = (_toLastRow, _toLastField);
      _toLastRow = _toLastField = false;
      afterBuild(() {
        if (down && _down.hasClients) {
          _silently(
            () => _down.jumpTo(
              (lineCount - math.min(lineCount, _fixedOrShown(lineCount))) *
                  WsMetrics.rowTable,
            ),
          );
        }
        if (sideways && _sideways.hasClients) {
          _silently(() => _sideways.jumpTo(_sideways.position.maxScrollExtent));
        }
      });
    }
    return OverlayPortal(
      controller: _rowHandles.handle,
      overlayChildBuilder: _rowHandles.handleView,
      child: OverlayPortal(
        controller: _rowHandles.menu,
        overlayChildBuilder: _rowHandles.menuView,
        child: OverlayPortal(
          controller: _fillTipShown,
          overlayChildBuilder: _fillTip,
          child: OverlayPortal(
            controller: _margin,
            overlayChildBuilder: _marginView,
            child: Padding(
              padding: const .symmetric(vertical: WsMetrics.space3),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  if (widget.fullPage && _picks.active)
                    Padding(
                      padding: const .only(bottom: WsMetrics.space3),
                      child: _picksBar(data!),
                    )
                  else if (widget.fullPage)
                    Padding(
                      padding: const .only(bottom: WsMetrics.space3),
                      child: Wrap(
                        alignment: .spaceBetween,
                        crossAxisAlignment: .center,
                        spacing: WsMetrics.space3,
                        runSpacing: WsMetrics.space2,
                        children: [
                          Wrap(
                            crossAxisAlignment: .center,
                            spacing: WsMetrics.space3,
                            runSpacing: WsMetrics.space2,
                            children: [
                              _looks(
                                'search',
                                0,
                                (_) => SizedBox(
                                  width: 260,
                                  child: _searchField(boxed: true),
                                ),
                              ),
                              if (database != null && _tab.filters.isNotEmpty)
                                ChipRow(
                                  items: _tab.filters,
                                  label: (filter) =>
                                      filterLabel(
                                        filter,
                                        database.fields,
                                        _cells.numbers,
                                        shownDays(_cells.days),
                                      ) ??
                                      '1 filter',
                                  removeTooltip: 'Remove filter',
                                  onRemove: (_) => _state.openTable(_block),
                                ),
                            ],
                          ),
                          if (database != null)
                            _looks('model', 0, (_) => _modelLine(database)),
                        ],
                      ),
                    )
                  else ...[
                    _looks('title', _hovered, (_) => _titleLine(database)),
                    _looks('tabs', 0, (_) => _tabStrip()),
                    if (_picks.active && data != null)
                      Padding(
                        padding: const .only(
                          top: WsMetrics.space1,
                          bottom: WsMetrics.space2,
                        ),
                        child: _picksBar(data),
                      )
                    else if (database != null && database.fields.isNotEmpty)
                      _looks(
                        'setup',
                        0,
                        (_) => _setupLine(
                          database,
                          sorts,
                          filters,
                          numberFormat,
                          days,
                        ),
                      ),
                    if (_rows.incomplete || (_joined?.incomplete ?? false))
                      const ClosedTablesNote(),
                    if (database == null && _read1)
                      TablePlaceholder(
                        !_tableDeleted
                            ? 'Liquid could not read this Table.'
                            : widget.view.tables.length > 1
                            ? 'The Tables of this View were deleted.'
                            : 'This Table was deleted.',
                        action: _tableDeleted
                            ? GhostButton(
                                label: 'Delete View',
                                onPressed: () => unawaited(_deleteView()),
                              )
                            : null,
                      ),
                  ],
                  if (database != null &&
                      !widget.fullPage &&
                      _tab.layout == .board)
                    BoardLayout(
                      data: data!,
                      tab: _tab,
                      group: _groupOf(database),
                      subGroup: _subGroupOf(database),
                      search: _search.isEmpty ? null : _search,
                      revision: _revision,
                      onAddGroup: () => unawaited(_addGroupField()),
                      onHide: (group, hidden) =>
                          _setHidden(_groupOf(database)!, group, hidden),
                      onFold: _toggleSubFold,
                      onLimit: (group, rows) =>
                          _setLimit(_groupOf(database)!.id, group, rows),
                      onTotal: _setTotal,
                      formula: _totalFormula,
                      inputs: _state.pendingPlacementsDropped,
                      height: _fixedHeight,
                      picks: _overTables ? null : _picks,
                    )
                  else if (database != null &&
                      !widget.fullPage &&
                      _tab.layout == .calendar)
                    CalendarLayout(
                      data: data!,
                      tab: _tab,
                      date: _dateOf(database),
                      month: _month,
                      revision: _revision,
                      onAddDate: () => unawaited(_addDateField()),
                      inputs: _state.pendingPlacementsDropped,
                      height: _fixedHeight,
                    )
                  else if (database != null)
                    Focus(
                      key: const Key('table grid'),
                      focusNode: _cells.cellsFocus,
                      includeSemantics: false,
                      child: CompositedTransformTarget(
                        link: _marginAnchor,
                        child: ClipRRect(
                          borderRadius: .circular(WsMetrics.radius),
                          child: Container(
                            foregroundDecoration: roundedBox(
                              null,
                              border: ws.border,
                            ),
                            child: Column(
                              crossAxisAlignment: .stretch,
                              children: [
                                if (fields.isEmpty)
                                  Container(
                                    height: _headerHeight,
                                    color: ws.subtle,
                                    alignment: .centerRight,
                                    child: SizedBox(
                                      width: _addWidth,
                                      child: AddField(
                                        onTap: () => unawaited(_addField()),
                                      ),
                                    ),
                                  )
                                else
                                  LayoutBuilder(
                                    builder: (context, constraints) => _grid(
                                      data!,
                                      fields,
                                      constraints.maxWidth,
                                      footer: held > 0 || filters.isNotEmpty,
                                      counted: _rowCount(
                                        numberFormat,
                                        held,
                                        filters,
                                      ),
                                    ),
                                  ),
                                if (fields.isEmpty)
                                  _NewRow(onTap: () => unawaited(_addRow())),
                                if (fields.isEmpty &&
                                    (held > 0 || filters.isNotEmpty))
                                  Container(
                                    height: _footerHeight,
                                    color: ws.subtle,
                                    padding: const .symmetric(horizontal: 10),
                                    alignment: .centerLeft,
                                    child: Text(
                                      _rowCount(numberFormat, held, filters),
                                      style: compactStyle(ws.textFaint),
                                    ),
                                  ),
                                for (final table
                                    in _overTables
                                        ? widget.view.tables
                                        : [_block])
                                  ReviewRemoved(table: table),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                  _belowCells(),
                  _foundChip(),
                  _pastedChip(),
                  if (_cells.error case final error?)
                    Padding(
                      padding: const .only(top: WsMetrics.space2),
                      child: Text(error, style: smallStyle(ws.danger)),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
