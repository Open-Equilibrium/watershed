import 'package:flutter/material.dart';
import 'package:intl/intl.dart' show NumberFormat;

import '../controls.dart';
import '../menu.dart';
import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_pickers.dart';
import 'chart_setup.dart';
import 'choice_anchor.dart';
import 'lookup.dart';
import 'matches.dart';
import 'pending_setup.dart';
import 'table_query.dart';

class const ChartUser(
  final String name,
  final String detail, {
  final bool table = false,
});

const chartPanelWidth = 320.0;

class const ChartPanel({
  super.key,
  required final Object group,
  required final String title,
  required final BridgeChartSetup setup,
  required final String? source,
  required final BridgeDatabase? database,
  final List<BridgeColumn> columns = const [],
  required final List<ChartSourceChoice> sources,
  final List<ChartUser> usedBy = const [],
  required final VoidCallback onClose,
  required final ValueChanged<ChartEdit> onEdit,
  required final NumberFormat numbers,
  required final String locale,
  required final bool Function(BridgeField field) offersThisRow,
  final List<BridgeField> rowDates = const [],
}) extends StatelessWidget {
  static ChartEdit _group(String? field) =>
      (now) => copiedChart(now, group: (field,));

  static ChartEdit _value(BridgeChartValue value, String? field) =>
      (now) => copiedChart(now, value: (value, field));

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final fields = database?.fields ?? const <BridgeField>[];
    String? nameOf(String? field) =>
        fields.byId(field)?.name ??
        columns.where((known) => known.id == field).firstOrNull?.name;
    final groups = <({String id, String name})>[
      for (final field in fields)
        if (field.kind == .select ||
            field.kind == .checkbox ||
            field.kind == .text)
          (id: field.id, name: field.name),
      for (final column in columns) (id: column.id, name: column.name),
    ];
    final numbers = <({String id, String name})>[
      for (final field in fields)
        if (field.kind == .number ||
            (field.kind == .formula && !setup.overTime))
          (id: field.id, name: field.name),
      for (final column in columns)
        if (column.number) (id: column.id, name: column.name),
    ];
    String valueName(BridgeChartValue value, String? field) => switch (value) {
      .count => 'Count of rows',
      .sum => 'Sum of ${nameOf(field) ?? '…'}',
      .average => 'Average of ${nameOf(field) ?? '…'}',
    };
    final heading = smallStyle(ws.textFaint, WsMetrics.fwMedium);
    final caption = smallStyle(ws.textFaint);
    final table = setup.table != null;
    final file = setup.source != null;
    final along = alongOf(setup, fields);
    return FloatingPanel(
      key: const Key('chart panel'),
      width: chartPanelWidth,
      padding: const .symmetric(
        horizontal: WsMetrics.space5,
        vertical: WsMetrics.space4,
      ),
      child: DefaultTextStyle.merge(
        style: compactStyle(ws.text),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space4,
            children: [
              Row(
                children: [
                  Icon(LucideIcons.barChart3, size: 16, color: ws.textFaint),
                  const SizedBox(width: WsMetrics.space3),
                  Expanded(
                    child: Text(
                      titled(title),
                      style: const TextStyle(
                        fontSize: WsMetrics.fsUi,
                        fontWeight: WsMetrics.fwSemibold,
                      ),
                    ),
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Close',
                    onPressed: onClose,
                  ),
                ],
              ),
              Text('Data', style: heading),
              _Field(
                group: group,
                label: 'Rows from',
                value: source ?? 'None',
                choices: [
                  (
                    'None',
                    setup.table == null &&
                        setup.block == null &&
                        setup.source == null,
                    () => onEdit(chartFrom(null)),
                  ),
                  for (final source in sources)
                    (
                      '${source.name} · ${source.detail}',
                      source.feeds(setup),
                      () => onEdit(chartFrom(source)),
                    ),
                ],
              ),
              if (table) _filter(fields),
              if (table || file) ...[
                _Field(
                  group: group,
                  label: 'Value',
                  value: valueName(setup.value, setup.field),
                  choices: [
                    (
                      'Count of rows',
                      setup.value == .count,
                      () => onEdit(_value(.count, null)),
                    ),
                    for (final measure in [
                      BridgeChartValue.sum,
                      BridgeChartValue.average,
                    ])
                      for (final field in numbers)
                        (
                          valueName(measure, field.id),
                          setup.value == measure && setup.field == field.id,
                          () => onEdit(_value(measure, field.id)),
                        ),
                  ],
                ),
                if (table) ..._time(fields, caption),
                if (along == null)
                  _Field(
                    group: group,
                    label: 'Group by',
                    value: nameOf(setup.group) ?? 'None',
                    choices: [
                      ('None', setup.group == null, () => onEdit(_group(null))),
                      for (final field in groups)
                        (
                          field.name,
                          field.id == setup.group,
                          () => onEdit(_group(field.id)),
                        ),
                    ],
                  ),
              ],
              _Field(
                group: group,
                label: 'Kind',
                value: chartKindName(setup.kind),
                choices: [
                  for (final kind in chartKinds(setup))
                    (
                      chartKindName(kind),
                      kind == setup.kind,
                      () => onEdit((now) => copiedChart(now, kind: kind)),
                    ),
                ],
              ),
              Text('Uses', style: heading),
              switch (source) {
                final source? => Container(
                  height: 32,
                  padding: const .symmetric(horizontal: WsMetrics.space3),
                  decoration: roundedBox(ws.subtle),
                  child: Row(
                    children: [
                      Icon(
                        table
                            ? LucideIcons.table
                            : file
                            ? LucideIcons.fileSpreadsheet
                            : LucideIcons.calculator,
                        size: 14,
                        color: ws.textFaint,
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(child: Text(source, overflow: .ellipsis)),
                      Text(
                        table
                            ? 'Table'
                            : file
                            ? 'Source'
                            : 'Calculation',
                        style: caption,
                      ),
                    ],
                  ),
                ),
                null => Text('No uses yet', style: caption),
              },
              Text('Used by', style: heading),
              if (usedBy.isEmpty)
                Text(
                  'No uses yet. A formula that reads this Chart appears here.',
                  style: caption,
                ),
              for (final user in usedBy)
                SizedBox(
                  height: 32,
                  child: Row(
                    children: [
                      Icon(
                        user.table ? LucideIcons.table : LucideIcons.calculator,
                        size: 14,
                        color: ws.textFaint,
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(child: Text(user.name, overflow: .ellipsis)),
                      Text(user.detail, style: caption),
                    ],
                  ),
                ),
              Text(
                'The data list offers Tables, Calculation Blocks and CSV Sources you may read. '
                'Removing a Connection leaves both Blocks in place.',
                style: caption,
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _filter(List<BridgeField> all) {
    final fields = chartFilterFields(all, overTime: setup.overTime);
    final filters = setup.filters;
    return _Anchored(
      group: group,
      label: 'Filter',
      value: switch (filters) {
        [] => 'None',
        [final only] =>
          filterLabel(only, all, numbers, shownDays(locale)) ?? '1 filter',
        _ => '${filters.length} filters',
      },
      menu: (close) => FilterMenu(
        fields: fields,
        filters: filters,
        numbers: numbers,
        locale: locale,
        offersThisRow: offersThisRow,
        onSet: (at, filter) => onEdit(
          (now) => copiedChart(
            now,
            filters: changed(
              now.filters,
              filters.length,
              at,
              filter == null ? null : (_) => filter,
            ),
          ),
        ),
        onClose: close,
      ),
    );
  }

  List<Widget> _time(List<BridgeField> fields, TextStyle caption) {
    final along = alongOf(setup, fields);
    final read = readsOverTime(setup, fields);
    String nameOf(ChartAlong along) =>
        '${fields.byId(along.field)?.name ?? 'Time'}, '
        'one step per ${unitName(along.unit)}';
    final offered = <ChartAlong>[
      for (final field in fields)
        if (field.kind == .date)
          for (final unit in BridgeGroupUnit.values)
            (field: field.id, unit: unit),
      if (read || setup.overTime)
        for (final unit in BridgeGroupUnit.values) (field: null, unit: unit),
    ];
    return [
      _Field(
        group: group,
        label: 'Along',
        value: along == null ? 'None' : nameOf(along),
        choices: [
          ('None', along == null, () => onEdit(chartAlong(null))),
          for (final choice in offered)
            (nameOf(choice), choice == along, () => onEdit(chartAlong(choice))),
        ],
      ),
      if (!read)
        Text(
          'Values over time need stored fields. The Value or a filter reads a '
          'formula, an ID or a button.',
          style: caption,
        ),
      if (along != null) ...[
        for (final (label, edge, open, edit) in [
          (
            'From',
            setup.from,
            setup.overTime ? 'The first known day' : 'The first date',
            (BridgeChartEdge? edge) =>
                onEdit((now) => copiedChart(now, from: (edge,))),
          ),
          (
            'To',
            setup.to,
            setup.overTime ? 'Today' : 'The last date',
            (BridgeChartEdge? edge) =>
                onEdit((now) => copiedChart(now, to: (edge,))),
          ),
        ])
          _Anchored(
            group: group,
            label: label,
            value: _edgeName(edge) ?? open,
            menu: (close) => _EdgeMenu(
              edge: edge,
              open: open,
              dates: rowDates,
              locale: locale,
              onEdge: edit,
              onClose: close,
            ),
          ),
      ],
      if (setup.overTime) ...[
        _Field(
          group: group,
          label: 'Compare with',
          value: setup.even ? _evenLine : 'Nothing',
          choices: [
            for (final (name, even) in const [
              ('Nothing', false),
              (_evenLine, true),
            ])
              (
                name,
                setup.even == even,
                () => onEdit((now) => copiedChart(now, even: even)),
              ),
          ],
        ),
        Text(overTimeNote, style: caption),
      ],
    ];
  }

  static const _evenLine = 'An even line down to 0';

  String? _edgeName(BridgeChartEdge? edge) => switch (edge) {
    BridgeChartEdge(:final day?) => switch (DateTime.tryParse(day)) {
      final day? => shownDays(locale).format(day),
      null => day,
    },
    BridgeChartEdge(:final field?) => switch (rowDates.byId(field)) {
      final field? => '${field.name} of this row',
      null => 'A date of this row',
    },
    _ => null,
  };
}

const overTimeNote =
    'Each step shows the rows as they stood that evening, with the values and '
    'filters of that evening. A day ends at midnight in your time zone, by the '
    'clock of the device that made each change. Days before the Table existed '
    'or was imported and rows deleted for good cannot be shown.';

class const _EdgeMenu({
  required final BridgeChartEdge? edge,
  required final String open,
  required final List<BridgeField> dates,
  required final String locale,
  required final ValueChanged<BridgeChartEdge?> onEdge,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<_EdgeMenu> createState() => _EdgeMenuState();
}

class _EdgeMenuState() extends State<_EdgeMenu> {
  late final _typed = TextEditingController(
    text: switch (DateTime.tryParse(widget.edge?.day ?? '')) {
      final day? => shownDays(widget.locale).format(day),
      null => '',
    },
  );
  var _picking = false;

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  void _choose(BridgeChartEdge? edge) {
    widget.onClose();
    if (edge != widget.edge) widget.onEdge(edge);
  }

  void _chooseDay(DateTime day) =>
      _choose(BridgeChartEdge(day: storedDays.format(day)));

  @override
  Widget build(BuildContext context) {
    final edge = widget.edge;
    if (_picking) {
      return DatePicker(
        text: _typed,
        locale: widget.locale,
        onDay: _chooseDay,
        onEnter: () => switch (parseDay(_typed.text, widget.locale)) {
          final day? => _chooseDay(day),
          null => widget.onClose(),
        },
        onClear: () => _choose(null),
        onClose: widget.onClose,
        onTab: (_) => widget.onClose(),
      );
    }
    return choiceMenu([
      (widget.open, edge == null, () => _choose(null)),
      for (final field in widget.dates)
        (
          '${field.name} of this row',
          edge?.field == field.id,
          () => _choose(BridgeChartEdge(field: field.id)),
        ),
      ('A day…', edge?.day != null, () => setState(() => _picking = true)),
    ]);
  }
}

class const _Field({
  required final Object group,
  required final String label,
  required final String value,
  required final List<Choice> choices,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _Anchored(
    group: group,
    label: label,
    value: value,
    menu: choosing(choices),
  );
}

class const _Anchored({
  required final Object group,
  required final String label,
  required final String value,
  required final Widget Function(VoidCallback close) menu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      children: [
        SizedBox(
          width: 88,
          child: Text(label, style: TextStyle(color: ws.textMuted)),
        ),
        Expanded(
          child: QueryAnchor(
            height: null,
            group: group,
            menu: menu,
            anchor: (toggle, _) => GestureDetector(
              key: Key('chart $label'),
              behavior: .opaque,
              onTap: toggle,
              child: Container(
                height: 28,
                padding: const .symmetric(horizontal: WsMetrics.space3),
                decoration: roundedBox(null, border: ws.borderStrong),
                child: Row(
                  children: [
                    Expanded(child: Text(value, overflow: .ellipsis)),
                    Icon(
                      LucideIcons.chevronDown,
                      size: 12,
                      color: ws.textFaint,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
