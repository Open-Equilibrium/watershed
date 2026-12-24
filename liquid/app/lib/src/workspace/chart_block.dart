import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart' show DateFormat, NumberFormat;

import '../controls.dart' show GhostButton;
import '../menu.dart';
import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'block_title_field.dart';
import 'explorer.dart' show untitled;
import 'follow.dart';
import 'chart_painter.dart';
import 'chart_panel.dart';
import 'chart_setup.dart';
import 'choice_anchor.dart';
import 'lookup.dart';
import 'page_block.dart';
import 'pending_setup.dart';
import 'source_kind.dart';
import 'table_cells.dart';
import 'time_chart.dart';
import '../rust/api/source.dart';
import 'workspace_state.dart';

const chartHeight = 180.0;

String chartSummary(BridgeChart chart, NumberFormat numbers) =>
    '${chartKindName(chart.setup.kind)} chart: ${[for (final point in chart.points) '${point.label} ${numbers.format(point.value)}'].join('; ')}';

class const ChartBlock({super.key, required super.views, required super.view})
    extends PageBlock {
  @override
  State<ChartBlock> createState() => _ChartBlockState();
}

class _ChartBlockState() extends NamedBlockState<ChartBlock> {
  this : super('Chart title');

  BridgeChart? _chart;
  BridgeDatabase? _database;
  List<BridgeColumn> _columns = const [];
  String? _watched;
  StreamSubscription<void>? _watch;
  Timer? _settle;
  List<ChartSourceChoice> _sources = const [];
  List<ChartUser> _users = const [];
  List<BridgeField> _rowDates = const [];
  Timer? _midnight;
  int _reads = 0;
  late final BlockWatch _changes;
  StreamSubscription<String>? _located;
  int _picture = 0;
  List<BridgeChange> _drawnFrom = const [];
  final _named = <BridgeResource>{};
  late final _namesFollowed = FollowedSources(
    _state.workspace,
    changed: () => mounted ? setState(_forgetTips) : null,
    failed: _report,
  );
  late final FollowedSources _sourcesFollowed = FollowedSources(
    _state.workspace,
    changed: () => unawaited(_read()),
    failed: _report,
  );
  final _panel = OverlayPortalController();

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;
  String get _block => widget.view.block;

  @override
  void initState() {
    super.initState();
    _changes = BlockWatch(
      widget.views,
      widget.view.block,
      _read,
      _report,
      settled: false,
    );
    _located = _state.located.listen((source) {
      if (source != _watched) return;
      _follow(source, again: true);
      unawaited(_read());
    });
  }

  @override
  void dispose() {
    _changes.dispose();
    unawaited(_watch?.cancel());
    unawaited(_located?.cancel());
    _settle?.cancel();
    _midnight?.cancel();
    _sourcesFollowed.dispose();
    _namesFollowed.dispose();
    super.dispose();
  }

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final answer = await _state.read(
        query(.chart, page: _page, block: _block),
      );
      final chart = answer.chart;
      if (!mounted || read != _reads) return;
      _sourcesFollowed.sync([
        ...answer.follows,
        if (_panel.isShowing) ...?chart?.usedBy,
      ], drawnFrom: answer.drawnFrom);
      final table = chart?.setup.table;
      final database = table == null
          ? null
          : (await _state.read(query(.database, block: table))).database;
      final source = chart?.setup.source;
      final columns = chart?.columns ?? const <BridgeColumn>[];
      final users = await _usersOf(chart?.usedBy ?? const []);
      if (!mounted || read != _reads) return;
      _follow(source);
      _drawAtMidnight(chart);
      setState(() {
        _forgetTips();
        _drawnFrom = answer.drawnFrom;
        _chart = chart;
        _database = database;
        _columns = columns;
        _users = users;
      });
    } on Object catch (error) {
      _report(error);
    }
  }

  void _forgetTips() {
    _picture++;
    _named.clear();
    _namesFollowed.sync(const []);
  }

  Future<BridgeChartMoves?> _movesOf(String step) async {
    final picture = _picture;
    try {
      final asked = query(.chartMoves, page: _page, block: _block, step: step);
      final answer = await _state.read(asked);
      if (!mounted || picture != _picture) return null;
      final moves = answer.moves;
      if (moves?.drawnAt != _chart?.drawnAt ||
          !_drawnFrom.every(answer.drawnFrom.contains)) {
        unawaited(_read());
        return null;
      }
      _named.addAll(answer.follows);
      _namesFollowed.sync([..._named], drawnFrom: answer.drawnFrom);
      return moves;
    } on Object catch (error) {
      _report(error);
      return null;
    }
  }

  void _drawAtMidnight(BridgeChart? chart) {
    _midnight?.cancel();
    if (chart == null || !chart.setup.overTime) return;
    final now = DateTime.now();
    final next = DateTime(now.year, now.month, now.day + 1);
    _midnight = Timer(
      next.difference(now) + const Duration(seconds: 1),
      () => unawaited(_read()),
    );
  }

  Future<void> _loadRowDates() async {
    try {
      final table = (await _state.rowPages.find(_page))?.table;
      if (table == null) return;
      final read = await _state.read(query(.database, block: table));
      final fields = read.database?.fields ?? const <BridgeField>[];
      if (!mounted) return;
      setState(
        () => _rowDates = [
          for (final field in fields)
            if (field.kind == .date) field,
        ],
      );
    } on Object catch (error) {
      _report(error);
    }
  }

  Future<List<ChartUser>> _usersOf(List<BridgeResource> readers) async {
    if (readers.isEmpty) return const [];
    final tables = (await _state.read(query(.tables))).tables;
    final users = <ChartUser>[];
    for (final reader in readers) {
      if (reader.kind == .table) {
        final table = tables.where((known) => known.id == reader.block);
        users.add(
          ChartUser(
            table.isEmpty ? untitled : table.first.name,
            'Table',
            table: true,
          ),
        );
        continue;
      }
      final views = (await _state.read(query(.views, page: reader.page))).views;
      final view = views.where((known) => known.block == reader.block);
      users.add(
        ChartUser(
          titled(view.firstOrNull?.title),
          'Calculation · ${_state.titleOf(reader.page!)}',
        ),
      );
    }
    return users;
  }

  void _follow(String? source, {bool again = false}) {
    if (source == _watched && !again) return;
    _watched = source;
    unawaited(_watch?.cancel());
    _watch = source == null
        ? null
        : _state.watchSource(source).listen((_) {
            _settle?.cancel();
            _settle = Timer(
              const Duration(milliseconds: 200),
              () => unawaited(_read()),
            );
          });
  }

  Future<void> _loadSources() async {
    try {
      final tables = _state.templates.offered(
        (await _state.read(query(.tables))).tables,
        page: _page,
      );
      final views = await _state.viewsOfPages();
      if (!mounted) return;
      setState(
        () => _sources = [
          for (final table in tables)
            ChartSourceChoice(table.name, 'Table', table: table.id),
          for (final (page, view) in views)
            if (view.kind == .calculation)
              ChartSourceChoice(
                titled(view.title),
                page == _page
                    ? 'Calculation'
                    : 'Calculation · ${_state.titleOf(page)}',
                page: page,
                block: view.block,
              ),
          for (final area in _state.areas.value)
            for (final source in _state.sources(area.id).value)
              if (tabular(source))
                ChartSourceChoice(source.name, 'Source', source: source.id),
        ],
      );
    } on Object catch (error) {
      _report(error);
    }
  }

  PendingSetup<BridgeChartSetup> get _pending {
    final (state, page, block) = (_state, _page, _block);
    final setup = _chart?.setup ?? _defaultSetup;
    return PendingSetup(state, 'chart/$block', setup, setup, () async {
      final stored = await state.read(query(.chart, page: page, block: block));
      return stored.chart?.setup ?? _defaultSetup;
    });
  }

  void _set(ChartEdit edit) {
    final saved = _pending.edit(
      edit,
      (next) => widget.views.write(
        mutation(.setChart, page: _page, block: _block, chart: next),
        [_block],
        shouldReport: unreported,
      ),
    );
    void show() => mounted ? setState(() {}) : null;
    show();
    unawaited(saved.onError((Object _, _) {}).whenComplete(show));
  }

  static Iterable<String> _notes(BridgeChart? chart) sync* {
    final axis = chart?.axis;
    if (axis == null) return;
    if (axis.undated > 0) {
      yield axis.undated == 1
          ? '1 row has no date and is not shown'
          : '${axis.undated} rows have no date and are not shown';
    }
    if (axis.cut) {
      yield 'Only the latest ${axis.steps.length} steps are shown';
    }
  }

  static const _defaultSetup = BridgeChartSetup(kind: .bar, value: .count);

  BridgeChartSetup get _setup => _pending.value;

  String? _sourceName(BridgeChart? chart) {
    final setup = _setup;
    if (chart != null && sameSource(setup, chart.setup)) return chart.source;
    return _sources.where((source) => source.feeds(setup)).firstOrNull?.name;
  }

  void _togglePanel() {
    if (_panel.isShowing) {
      setState(_panel.hide);
      return;
    }
    unawaited(_loadSources());
    unawaited(_loadRowDates());
    unawaited(_read());
    setState(_panel.show);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final chart = _chart;
    final locale = Localizations.localeOf(context);
    final numbers = NumberFormat.decimalPattern(
      intlLocale(locale, NumberFormat.localeExists),
    )..maximumFractionDigits = 2;
    final days = intlLocale(locale, DateFormat.localeExists);
    final faint = smallStyle(ws.textFaint);
    return AnchoredMenu(
      controller: _panel,
      group: _panel,
      beside: chartPanelWidth,
      minLeft: WsMetrics.widthSide,
      height: 600,
      onTapOutside: (_) {
        if (_panel.isShowing) setState(_panel.hide);
      },
      menu: (_) => ChartPanel(
        group: _panel,
        title: widget.view.title,
        setup: _setup,
        source: _sourceName(chart),
        database: _setup.table == chart?.setup.table ? _database : null,
        columns: _setup.source == chart?.setup.source ? _columns : const [],
        sources: _sources,
        usedBy: _users,
        onClose: _togglePanel,
        onEdit: _set,
        numbers: numbers,
        locale: days,
        offersThisRow: (field) => _state.offersThisRow(_page, field.link),
        rowDates: _rowDates,
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          SizedBox(
            height: 32,
            child: Row(
              children: [
                Icon(LucideIcons.barChart3, size: 16, color: ws.textFaint),
                const SizedBox(width: WsMetrics.space3),
                Expanded(
                  child: BlockTitleField(
                    controller: name.controller,
                    focusNode: nameFocus,
                  ),
                ),
                QueryAnchor(
                  height: null,
                  menu: choosing([
                    for (final kind in chartKinds(_setup))
                      (
                        chartKindName(kind),
                        kind == _setup.kind,
                        () => _set((now) => copiedChart(now, kind: kind)),
                      ),
                  ]),
                  anchor: (toggle, _) => _Chip(
                    key: const Key('chart kind'),
                    label: chartKindName(_setup.kind),
                    onTap: toggle,
                  ),
                ),
                if (chart?.problem == null) ...[
                  const SizedBox(width: WsMetrics.space3),
                  GestureDetector(
                    key: const Key('chart data'),
                    behavior: .opaque,
                    onTap: _togglePanel,
                    child: Text(switch (chart?.source) {
                      final source? => 'from ${titled(source)}',
                      null => 'Choose data',
                    }, style: faint),
                  ),
                ],
              ],
            ),
          ),
          SizedBox(
            height: chartHeight,
            child: switch (chart) {
              null => const SizedBox.shrink(),
              BridgeChart(:final problem?) => Center(
                child: Wrap(
                  alignment: .center,
                  crossAxisAlignment: .center,
                  spacing: WsMetrics.space3,
                  runSpacing: WsMetrics.space2,
                  children: [
                    Text(
                      problem,
                      textAlign: .center,
                      style: compactStyle(ws.textMuted),
                    ),
                    GhostButton(
                      key: const Key('chart data'),
                      label: 'Choose data',
                      onPressed: _togglePanel,
                    ),
                  ],
                ),
              ),
              BridgeChart(source: null) => Center(
                child: Text(
                  'Choose its data from a Table, a calculation or a Source',
                  style: faint,
                ),
              ),
              BridgeChart(:final points) when points.isEmpty => Center(
                child: Text(
                  chart.setup.overTime
                      ? 'Nothing is known for this time'
                      : 'No data yet',
                  style: faint,
                ),
              ),
              BridgeChart(:final axis?, setup: BridgeChartSetup(:final kind))
                  when kind != .pie =>
                Semantics(
                  label:
                      '${chartKindName(kind)} chart: '
                      '${TimeScale(chart, axis, numbers, days).summary}',
                  child: TimeChart(
                    picture: _picture,
                    chart: chart,
                    axis: axis,
                    numbers: numbers,
                    locale: days,
                    moves: _movesOf,
                    fields: _database?.fields ?? const [],
                  ),
                ),
              BridgeChart(:final points, setup: BridgeChartSetup(kind: .line))
                  when points.length < 2 =>
                Center(child: Text('A line needs two points', style: faint)),
              final chart => Semantics(
                label: chartSummary(chart, numbers),
                child: CustomPaint(
                  painter: ChartPainter(
                    points: chart.points,
                    kind: chart.setup.kind,
                    colors: [ws.data1, ws.data2, ws.data3],
                    text: DefaultTextStyle.of(context).style.copyWith(
                      fontSize: WsMetrics.fsCaption,
                      color: ws.textFaint,
                      fontFeatures: const [.tabularFigures()],
                    ),
                    line: ws.border,
                    numbers: numbers,
                  ),
                  size: .infinite,
                ),
              ),
            },
          ),
          for (final note in _notes(chart)) Text(note, style: faint),
        ],
      ),
    );
  }
}

class const _Chip({
  super.key,
  required final String label,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return GestureDetector(
      behavior: .opaque,
      onTap: onTap,
      child: Container(
        height: 24,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: roundedBox(ws.subtle),
        child: Row(
          mainAxisSize: .min,
          children: [
            Text(label, style: compactStyle(ws.textMuted)),
            const SizedBox(width: WsMetrics.space1),
            Icon(LucideIcons.chevronDown, size: 12, color: ws.textFaint),
          ],
        ),
      ),
    );
  }
}
