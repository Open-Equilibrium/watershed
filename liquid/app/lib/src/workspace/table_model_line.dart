import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../rust/api/local_model.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ai_value.dart' show computerNamed;
import 'fill_dialogs.dart';
import 'local_model.dart';
import 'lookup.dart';
import 'model_offer.dart';
import 'workspace_state.dart';

typedef _Offered = ({BridgeField field, int empty, int all});

typedef _Said = ({String text, String? action, VoidCallback? run});

class const TableModelLine({
  super.key,
  required final WorkspaceState state,
  required final String table,
  required final BridgeDatabase database,
  required final int revision,
  required final List<BridgeHeldRow> held,
  required final ValueChanged<BridgeHeldRow> onHeld,
  final Widget? note,
}) extends StatefulWidget {
  static const fewestRows = 10;
  static const roomForNote = 720.0;

  @override
  State<TableModelLine> createState() => _TableModelLineState();
}

class _TableModelLineState() extends State<TableModelLine> {
  late final _local = widget.state.localModel;
  _Offered? _offered;
  int? _counted;
  List<BridgeRowsWaiting> _elsewhere = const [];
  (int, List<BridgeWaiting>)? _askedElsewhere;

  @override
  void initState() {
    super.initState();
    _local.addListener(_look);
    _local.offers.addListener(_look);
    widget.state.automations.addListener(_look);
    _read();
  }

  void _read() {
    unawaited(_count());
    unawaited(_countElsewhere());
  }

  @override
  void didUpdateWidget(TableModelLine old) {
    super.didUpdateWidget(old);
    if (old.revision != widget.revision) _read();
  }

  @override
  void dispose() {
    _local.removeListener(_look);
    _local.offers.removeListener(_look);
    widget.state.automations.removeListener(_look);
    super.dispose();
  }

  void _look() {
    if (!mounted) return;
    setState(() {});
    _read();
  }

  Iterable<BridgeWorkspaceAutomation> get _filling =>
      widget.state.automations.value.where(
        (automation) =>
            automation.setup.trigger?.table == widget.table &&
            fillOf(automation.setup) != null,
      );

  bool get _mayOffer => _local.offers.allows(.table) && _filling.isEmpty;

  Future<int> _rows(List<BridgeFilter> filters) async =>
      (await widget.state.read(
        query(.rows, block: widget.table, limit: 0, filters: filters),
      )).count;

  Future<int> _emptyRows(List<String> fields) async =>
      await _rows(const []) -
      await _rows([
        for (final field in fields)
          BridgeFilter(field: field, matches: .notEmpty),
      ]);

  Future<void> _count() async {
    if (!_mayOffer || _counted == widget.revision) return;
    _counted = widget.revision;
    final revision = widget.revision;
    _Offered? found;
    try {
      final all = await _rows(const []);
      if (all >= TableModelLine.fewestRows) {
        for (final field in widget.database.fields) {
          if (field.kind != .select || !fillableField(field)) continue;
          final empty = await _emptyRows([field.id]);
          if (empty * 2 <= all) continue;
          found = (field: field, empty: empty, all: all);
          break;
        }
      }
    } on Object catch (error) {
      if (mounted) widget.state.readFailed(error);
      return;
    }
    if (mounted && revision == widget.revision) {
      setState(() => _offered = found);
    }
  }

  Future<void> _countElsewhere() async {
    final asks = _filling.isEmpty ? null : (widget.revision, _local.waiting);
    if (asks == _askedElsewhere) return;
    _askedElsewhere = asks;
    var found = const <BridgeRowsWaiting>[];
    try {
      if (asks != null) {
        found = await widget.state.workspace.rowsWaiting(table: widget.table);
      }
    } on Object catch (error) {
      if (mounted) widget.state.readFailed(error);
      return;
    }
    if (!mounted || asks != _askedElsewhere) return;
    if (found.isEmpty && _elsewhere.isEmpty) return;
    setState(() => _elsewhere = found);
  }

  Future<void> _setUp(BridgeField field) async {
    final model = _local.model;
    if (model == null) return;
    final chosen = await askFillSetup(context, (
      database: widget.database,
      fill: [field.id],
      emptyRows: _emptyRows,
    ), model);
    if (chosen == null) return;
    final made = await _local.setUp(
      table: widget.table,
      name: 'Fill in ${namesOf(widget.database, chosen.fill.fill)}',
      fill: chosen.fill,
      emptyNow: chosen.emptyNow,
      everyNew: chosen.everyNew,
      start: chosen.start,
    );
    if (made != null && !chosen.start) widget.state.showAutomation?.call(made);
  }

  _Said? _working() {
    final model = _local.model;
    final progress = _local.progressOn(widget.table);
    if (model == null ||
        progress == null && !_filling.any((automation) => automation.on_)) {
      return null;
    }
    if (_local.keepsStopping) {
      return (
        text: 'The local model keeps stopping',
        action: 'Try again',
        run: _local.tryAgain,
      );
    }
    return switch (model.stage) {
      .loading => (
        text: 'Local model, ${loadedOf(model)}, then it starts',
        action: 'Pause',
        run: () => unawaited(_local.pause()),
      ),
      .paused => (
        text: 'Local model paused, ${loadedOf(model)}',
        action: 'Resume',
        run: () => unawaited(_local.load()),
      ),
      .interrupted => (
        text: 'Download of the local model stopped',
        action: 'Try again',
        run: () => unawaited(_local.load()),
      ),
      .checking => (
        text: 'Checking the local model, then it starts',
        action: null,
        run: null,
      ),
      .ready when progress != null && progress.total > 1 => (
        text:
            'AI fills in ${_fieldsOf(progress.automation)}, '
            '${progress.done} of ${progress.total}',
        action: 'Stop',
        run: () => unawaited(_local.stop(progress.automation)),
      ),
      _ => null,
    };
  }

  String _fieldsOf(String automation) => namesOf(
    widget.database,
    switch (_filling.where((known) => known.id == automation).firstOrNull) {
      final known? => fillOf(known.setup)!.fill,
      null => const [],
    },
  );

  List<_Said> _waiting() => [
    if (widget.held case [final first, ...])
      (
        text: '${plural(widget.held.length, 'row')} held back',
        action: null,
        run: () => widget.onHeld(first),
      ),
    if (_local.failedOn(widget.table) case final failed when failed.isNotEmpty)
      (
        text: 'AI could not fill in ${plural(failed.length, 'row')}',
        action: 'Try again',
        run: () => unawaited(_local.retry(failed)),
      ),
    if (_local.openOn(widget.table) case final open when open > 0)
      (
        text: open == 1
            ? '1 row waits for a person'
            : '$open rows wait for a person',
        action: null,
        run: null,
      ),
    for (final BridgeRowsWaiting(:computer, :rows) in _elsewhere)
      (
        text:
            '${rows == 1 ? '1 row waits' : '$rows rows wait'} for ${computerNamed(computer)}',
        action: null,
        run: null,
      ),
  ];

  @override
  Widget build(BuildContext context) {
    final working = _working();
    final waiting = _waiting();
    final muted = compactStyle(context.ws.textMuted);
    if (working == null && waiting.isEmpty) {
      final offered = _offered;
      if (offered == null || !_mayOffer) {
        return widget.note ?? const SizedBox.shrink();
      }
      return ModelOffer(
        state: widget.state,
        place: .table,
        text:
            '${titled(offered.field.name)} is empty in ${offered.empty} of '
            '${offered.all} rows. AI can fill it in on $thisComputer.',
        action: 'Set up…',
        onAction: () => unawaited(_setUp(offered.field)),
        around: _beside,
        otherwise: widget.note,
      );
    }
    final said = [?working, ...waiting];
    return _beside(
      Row(
        key: const Key('table model line'),
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          for (final (at, each) in said.indexed) ...[
            if (at > 0) Text('·', style: muted),
            Flexible(
              child: InkWell(
                onTap: each.action == null ? each.run : null,
                child: Text(
                  each.text,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: muted,
                ),
              ),
            ),
            if (each.action case final action?)
              SecondaryButton(label: action, onPressed: each.run),
          ],
        ],
      ),
    );
  }

  Widget _beside(Widget line) => switch (widget.note) {
    null => line,
    final note => LayoutBuilder(
      builder: (context, constraints) => Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          Flexible(child: line),
          if (constraints.maxWidth >= TableModelLine.roomForNote) note,
        ],
      ),
    ),
  };
}
