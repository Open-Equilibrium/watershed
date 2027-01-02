import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../confirm.dart';
import 'address_view.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../format.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import '../menu.dart';
import '../pasted_keys/name_text.dart';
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
import '../search_menu.dart';
import '../told.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../kept_looks.dart';
import '../rust/third_party/liquid_core.dart';
import 'cell_fill.dart';
import 'cell_face.dart';
import 'cell_values.dart';
import 'choice_anchor.dart';
import 'condition_editor.dart';
import 'region.dart';
import 'block_handle.dart';
import 'board_layout.dart';
import 'calendar_layout.dart';
import 'field_menu.dart';
import 'field_panel.dart';
import 'field_rules.dart';
import 'formula_field.dart';
import 'formula_text.dart';
import 'held_row.dart';
import 'import_files.dart';
import 'joined_data.dart';
import 'joined_dialogs.dart';
import 'joined_menus.dart';
import 'move_rows.dart';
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
import 'row_delete.dart';
import 'row_page_mark.dart';
import 'comments.dart' show CommentCount;
import 'table_cells.dart';
import 'table_data.dart';
import 'table_export_dialog.dart';
import 'table_query.dart';
import 'table_range.dart';
import 'table_groups.dart';
import 'table_model_line.dart';
import 'table_selection.dart';
import 'table_rows.dart';
import 'windowed_list.dart' show windowItems;
import 'table_tabs.dart';
import 'roles.dart' show ProtectedMark;
import 'table_view_parts.dart';
import 'total_menu.dart';
import 'follow.dart';
import 'page_block.dart';
import 'page_template.dart';
import 'page_views.dart';
import 'several_values.dart';
import 'pending_values.dart';
import 'paste.dart';
import 'paste_questions.dart';
import 'pending_setup.dart';
import 'reread.dart';
import 'same_content.dart';
import 'unsaved_value.dart';
import 'workspace_state.dart';

part 'table_block_data.dart';
part 'table_block_tabs.dart';
part 'table_block_query.dart';
part 'table_block_layouts.dart';
part 'table_block_grid.dart';
part 'list_layout.dart';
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
  final BridgeFilter? linkedFilter,
}) extends PageBlock {
  @override
  State<TableBlock> createState() => _TableBlockState();
}

class _TableBlockState() extends State<TableBlock> implements CellDrop {
  final _titleFocus = FocusNode(debugLabel: 'View title');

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
  RowGroup? _listEntry;
  final _entryKey = GlobalKey();
  String? _listHover;
  ({int line, GroupPlace? place})? _newSelected;

  List<BridgeField> get _fields =>
      _joined?.shownFields ?? _database?.fields ?? const [];
  late final _rows = TableRows(
    state: _state,
    block: _block,
    page: _table.onPage,
    setup: () => _rowsSetup,
    report: _report,
    view: _overTables ? widget.view.id : null,
    tables: widget.view.tables,
  );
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
  int _readsAtRowAdd = 0;

  Future<BridgeNewField>? _addingField;
  final _nameKey = GlobalKey();
  int _nameInput = 0;

  late final CellSelection _cells = CellSelection(
    rowAt: _rows.at,
    rowCount: () => _rows.count ?? 0,
    fields: () => _fields,
    naming: () => _addingField == null ? null : _newName,
    dataOf: _dataOf,
    typeFound: _typeFound,
    reveal: _reveal,
    leave: _leave,
    report: (problem) => scheduleMicrotask(() => _state.report(problem)),
    save: (file) => saveCopy(_state, file),
    pressed: (event, command) => Keymap.of(context).pressed(event, command),
    hasNew: () => _tab.layout == .table && !_overTables && _rows.count != null,
    insertBelow: (after, field) => unawaited(
      _overTables || _tab.layout != .table
          ? _insertRow(after)
          : _addRow(after: after, field: field, edit: false),
    ),
    pending: _state.pendingValues,
    table: () => _block,
    saveNew: (draft, next) =>
        _state.track(_addRow(draft: draft, field: next, edit: false)),
    removeRow: (row) => unawaited(_removeRow(row)),
    openRow: _openRow,
    openAgent: (row) => openRowAgent(_state, row.table ?? _block, row),
    keyAt: _rows.keyAt,
    fieldIn: _nativeField,
    absent: _isAbsent,
  )..addListener(_cellsChanged);

  late final _range = RangeSelection(cells: _cells, load: _rows.load)
    ..addListener(_rangeChanged);

  late final _fill = CellFill(
    read: (rows) async => (await _fillFrom(_fillSource!, rows)).fill,
    shown: (fill, start, limit) => _state.workspace.fillShown(
      fill: fill,
      region: _region,
      start: start,
      limit: limit,
    ),
    text: _filledText,
    write: (rows) => unawaited(_fillRows(_fillSource!, rows)),
  )..addListener(_fillChanged);

  late final _grip = CellDrag(eager: true)
    ..follow(() => _held && !_filling ? _cornerDrag : _fillDrag);

  final _fillTipShown = OverlayPortalController();
  _Picked? _fillSource;
  (RowPicture, CellRange?)? _fillPosition;
  _FillOffer? _fillOffer;

  late final _summary = Reread(_summarize);
  bool _summed = false;
  Timer? _announcing;
  String? _lastAnnouncement;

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

  bool _read1 = false;

  bool _hovered = false;
  bool _headerHovered = false;

  final _tools = GlobalKey<RowPicksBarState>();
  late final _picks = RowPicks(
    table: PickSource(rows: _listedRows, shown: _rowsShown),
    page: widget.views.picks,
  )..addListener(_picksChanged);
  final _margin = OverlayPortalController();
  final _marginAnchor = LayerLink();
  bool _marginHovered = false;
  Future<int>? _reaching;
  int? _selectingTurn;
  Timer? _selecting;
  int _rowReads = 0;

  StreamSubscription<String>? _settled;

  int _reads = 0;
  Future<void> _lastRead = Future.value();

  String? _tabId;
  late BridgeTab _shownTab;
  late BridgeTab? _linkedTab = widget.linkedFilter == null
      ? null
      : copiedTab(tabOfLayout(.table), filters: [?widget.linkedFilter]);

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;
  String get _block => widget.view.block;
  TableWriter get _table => TableWriter(widget.views, _block, fields: _fields);

  final _looks = KeptLooks<Object>();

  @override
  void setState(VoidCallback change) {
    _looks.clear();
    super.setState(change);
  }

  void _update(VoidCallback change) => setState(change);

  void _point(VoidCallback change) => super.setState(change);

  void _cellsChanged() {
    if (!_cells.movedOnly) return _changed();
    _follow(_point);
    _announceLater();
  }

  void _changed() => _follow(_update);

  void _follow(void Function(VoidCallback change) redraw) {
    if (!mounted) return;
    final previous = _cells.selected;
    _cells.relocate(_indexOf);
    if (_tab.layout == .list &&
        previous != null &&
        _cells.selected == null &&
        _cells.cellsFocus.hasPrimaryFocus &&
        (_rows.count ?? 0) > 0 &&
        _fields.isNotEmpty) {
      _cells.select(math.min(previous.$1, _rows.count! - 1), _titleIndex);
    }
    _range.relocate(_indexOf);
    _findPendingRow();
    _rowHandles.read();
    if (_rows.reads != _rowReads) {
      _rowReads = _rows.reads;
      if (_newSelected case final selected?) {
        final place = selected.place;
        final line = place == null
            ? (_rows.lines == null ? _rows.count : null)
            : _rows.lines?.footerOf(place);
        _newSelected = line == null ? null : (line: line, place: place);
      }
      if (_range.several) unawaited(_summary());
      if (_showsTable) unawaited(_picks.recheck());
    }
    redraw(() {});
  }

  void _valuesChanged() {
    if (!_showsTable) return;
    final tables = [_block, ...widget.view.tables];
    final touched = _state.pendingValues.touched;
    if (!touched.any((at) => tables.contains(at.table))) return;
    _point(() {});
    if (_cells.cellsFocus.hasPrimaryFocus &&
        !_range.several &&
        !_cells.entered) {
      if (_cells.target case (final row, _, _)) {
        final at = (table: row.table ?? _block, row: row.id);
        if (touched.contains(at)) _announceLater(changed: true);
      }
    }
  }

  void _moved() {
    if (_scrollingItself) return;
    _fieldMenus.close();
    _rowHandles.closeMenu();
    _cells.leavePick();
  }

  void _enterGrid() {
    if (!_read1 || widget.views.enterBlock.value != widget.view.id) return;
    widget.views.enterBlock.value = null;
    if (_cells.cellsFocus.context == null) {
      Focus.of(context, createDependency: false).requestFocus();
    } else {
      if (!_cells.editing && !_cells.picking) {
        _picks.clear();
        _newSelected = null;
        if (_cells.selected != null) _cells.clear();
      }
      _cells.cellsFocus.requestFocus();
    }
    PageViews.show(context);
  }

  void _takeCaret() {
    final caret = widget.views.caret.value;
    if (caret == null || caret.view != widget.view.id) return;
    widget.views.caret.value = null;
    _titleFocus.requestFocus();
  }

  ({String row, String? field, bool edit})? _pending;

  void _forgetRow() => _pending = null;

  String? _broughtRow;

  void _findPendingRow() {
    final pending = _pending;
    if (pending == null || _rows.count == null) return;
    final row = pending.row;
    if (_rows.indexWhere((shown) => rowKey(shown) == row) case final at?) {
      _pending = null;
      final field = pending.field == null
          ? (_tab.layout == .list ? _titleIndex : 0)
          : _fields.indexWhere((f) => f.id == pending.field);
      if (field < 0) return;
      if (pending.edit) return _cells.enter(at, field);
      _cells.select(at, field);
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
    if (!mounted || at != null || _pending?.row != row) return;
    if (widget.row == row && _shownTab.filters.isNotEmpty) {
      final next = _tabs
          .skipWhile((tab) => tab.id != _shownTab.id)
          .skip(1)
          .where((tab) => tab.layout == .table || tab.layout == .list)
          .firstOrNull;
      if (next != null) {
        _choose(next.id);
        return;
      }
      _state.hiddenByFilter(_block, row);
    }
    _pending = null;
  }

  void _lookUpRow() {
    final row =
        widget.row ?? (_showsTable ? _state.returnsTo(_page, _block) : null);
    if (row == null) return;
    if (widget.row != null) {
      final tab = _tabs
          .where((tab) => tab.layout == .table || tab.layout == .list)
          .firstOrNull;
      if (tab == null) {
        afterBuild(() => _state.inform('This View has no Table tab.'));
        return;
      }
      _tabId = tab.id;
    }
    _pending = (row: row, field: null, edit: false);
    afterBuild(_findPendingRow);
  }

  @override
  void initState() {
    super.initState();
    _cells.rangeKeys = _rangeKey;
    _rows.addListener(_changed);
    _lookUpRow();
    _shownTab = _tab;
    widget.views.cellDrops[widget.view.id] = this;
    widget.views.blockRows[widget.view.id] = _viewRows;
    widget.views.tableQueries[widget.view.id] = () =>
        (tab: _tab, search: _rowsSetup.search, month: _month, export: _export);
    _sideways
      ..addListener(_closeFieldMenu)
      ..addListener(_scrolled);
    _down.addListener(_scrolled);
    _finished = [
      _state.finishing.addFitting(
        _cells.finish,
        values: () => [
          _cells.selected,
          _cells.editVersion,
          _cells.edit.text,
          _cells.pickText.text,
        ],
      ),
      _state.finishing.add(_fieldMenus.renameTyped),
      _state.finishing.add(_endNaming),
    ];
    _state.pendingPlacementsDropped.addListener(_forgetRow);
    _state.pendingValues.addListener(_valuesChanged);
    _settled = widget.views.settled
        .where((settled) => settled == _block)
        .listen((_) => unawaited(_read()));
    widget.views.enterBlock.addListener(_enterGrid);
    widget.views.caret.addListener(_takeCaret);
    afterBuild(_takeCaret);
    if (_linkedTab == null) unawaited(_recall());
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
    _titleFocus.dispose();
    if (widget.views.cellDrops[widget.view.id] == this) {
      widget.views.cellDrops.remove(widget.view.id);
      widget.views.blockRows.remove(widget.view.id);
      widget.views.tableQueries.remove(widget.view.id);
    }
    _pageScroll?.removeListener(_moved);
    unawaited(_followed?.cancel());
    if (_overTables) _followedTables.dispose();
    _joinedTables.dispose();
    unawaited(_settled?.cancel());
    widget.views.enterBlock.removeListener(_enterGrid);
    widget.views.caret.removeListener(_takeCaret);
    _state.pendingPlacementsDropped.removeListener(_forgetRow);
    _state.pendingValues.removeListener(_valuesChanged);
    _rows.dispose();
    _sideways.dispose();
    _down.dispose();
    _searchSettle?.cancel();
    _searchText.dispose();
    _searchFocus.dispose();
    _fieldMenus.renameTyped();
    _endNaming(closing: true);
    _newName.dispose();
    _newNameFocus.dispose();
    _fieldMenus.dispose();
    _rowHandles.dispose();
    _stopSelecting();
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
    if (!_cells.finish()) {
      _cells.keepDraft('${_cells.error} The Table closed.');
    }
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
    state: _state,
    select: _selectColumn,
    ids: _newId,
    custom: _overTables ? _columnMenu : null,
    linked: (field) => _linkedFields[field] ?? const [],
    fieldOf: (id) => _database?.fields.byId(id),
    fields: () => _database?.fields ?? const [],
    table: () => (_block, _database?.name ?? ''),
    formula: (field, formula, version) => _table.write(
      _table.change(
        .setFieldFormula,
        field: field,
        text: formula,
        version: version,
      ),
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
    option: (field, option, name, color) => _writeField(
      _table.change(
        option == null ? .addOption : .setOption,
        field: field,
        option: option,
        text: name,
        color: color,
      ),
    ),
    prefix: (field, prefix) =>
        _table.ask(_table.change(.setPrefix, field: field, prefix: prefix)),
    remove: _removeField,
  )..addListener(_menusChanged);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final database = _database;
    if (_read1 && widget.views.enterBlock.value == widget.view.id) {
      afterBuild(_enterGrid);
    }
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
                  if (!widget.fullPage)
                    _looks('title', _hovered, (_) => _titleLine(database))
                  else if (database != null)
                    _looks('model', 0, (_) => _modelLine(database)),
                  if (_linkedTab == null) _looks('tabs', 0, (_) => _tabStrip()),
                  if (_picks.active && data != null)
                    Padding(
                      padding: const .only(
                        top: WsMetrics.space1,
                        bottom: WsMetrics.space2,
                      ),
                      child: _picksBar(data),
                    )
                  else if (_linkedTab != null && database != null)
                    Wrap(
                      crossAxisAlignment: .center,
                      spacing: WsMetrics.space3,
                      runSpacing: WsMetrics.space2,
                      children: [
                        SizedBox(width: 260, child: _searchField()),
                        _filterControl(database),
                      ],
                    )
                  else if (database != null && database.fields.isNotEmpty)
                    _looks(
                      'setup',
                      0,
                      (_) => _setupLine(database, sorts, days),
                    ),
                  unsavedDraft(
                    _state,
                    _block,
                    database?.fields,
                    _cells.refused,
                  ),
                  if (_showsTable &&
                      filters.isNotEmpty &&
                      _rows.count != null &&
                      held == 0 &&
                      _search.isEmpty)
                    TablePlaceholder(
                      'No rows match these filters.',
                      action: GhostButton(
                        label: _linkedTab == null
                            ? 'Clear filters for everyone'
                            : 'Clear filters',
                        onPressed: () => unawaited(
                          _edit((tab) => copiedTab(tab, filters: const [])),
                        ),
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
                      action: _tableDeleted && !widget.fullPage
                          ? GhostButton(
                              label: 'Delete View',
                              onPressed: () => unawaited(_deleteView()),
                            )
                          : null,
                    ),
                  if (database != null && _tab.layout == .board)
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
                  else if (database != null && _tab.layout == .calendar)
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
                        child: FocusRing(
                          shown: _cells.entered,
                          shape: roundedShape,
                          child: _tab.layout == .list
                              ? OneStop(child: _listLayout(data!))
                              : ClipRRect(
                                  borderRadius: .circular(WsMetrics.radius),
                                  child: Container(
                                    foregroundDecoration: roundedBox(
                                      null,
                                      border: ws.border,
                                    ),
                                    child: OneStop(
                                      child: Column(
                                        crossAxisAlignment: .stretch,
                                        children: [
                                          if (fields.isEmpty)
                                            Container(
                                              height: _headerHeight,
                                              color: ws.subtle,
                                              alignment: .centerRight,
                                              child: SizedBox(
                                                width: _addFieldWidth,
                                                child: _addFieldHeader(),
                                              ),
                                            )
                                          else
                                            LayoutBuilder(
                                              builder: (context, constraints) =>
                                                  _grid(
                                                    data!,
                                                    fields,
                                                    constraints.maxWidth,
                                                    footer:
                                                        held > 0 ||
                                                        filters.isNotEmpty,
                                                    counted: _rowCount(
                                                      numberFormat,
                                                      held,
                                                      filters,
                                                    ),
                                                  ),
                                            ),
                                          if (fields.isEmpty)
                                            _NewRow(
                                              onTap: () => unawaited(_addRow()),
                                            ),
                                          if (fields.isEmpty &&
                                              (held > 0 || filters.isNotEmpty))
                                            Container(
                                              height: _footerHeight,
                                              color: ws.subtle,
                                              padding: const .symmetric(
                                                horizontal: 10,
                                              ),
                                              alignment: .centerLeft,
                                              child: Text(
                                                _rowCount(
                                                  numberFormat,
                                                  held,
                                                  filters,
                                                ),
                                                style: compactStyle(
                                                  ws.textFaint,
                                                ),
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
                      ),
                    ),
                  _belowCells(),
                  _foundChip(),
                  _pastedChip(),
                  if (_cells.error ?? _cells.refused?.refusal case final error?
                      when !_cells.picking)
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
