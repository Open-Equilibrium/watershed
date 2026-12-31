import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';
import 'field_rules.dart';
import 'lookup.dart';

typedef ChartEdit = BridgeChartSetup Function(BridgeChartSetup now);

typedef ChartAlong = ({String? field, BridgeGroupUnit unit});

String chartKindName(ChartKind kind) => switch (kind) {
  .bar => 'Bar',
  .line => 'Line',
  .pie => 'Pie',
};

String unitName(BridgeGroupUnit unit) => switch (unit) {
  .day => 'day',
  .week => 'week',
  .month => 'month',
};

List<ChartKind> chartKinds(BridgeChartSetup setup) => [
  for (final kind in ChartKind.values)
    if (kind != .pie || !setup.overTime) kind,
];

class const ChartSourceChoice(
  final String name,
  final String detail, {
  final String? table,
  final String? page,
  final String? block,
  final String? source,
}) {
  bool feeds(BridgeChartSetup setup) =>
      (table, page, block, source) ==
      (setup.table, setup.page, setup.block, setup.source);
}

bool sameSource(BridgeChartSetup a, BridgeChartSetup b) =>
    (a.table, a.page, a.block, a.source) ==
    (b.table, b.page, b.block, b.source);

BridgeChartSetup copiedChart(
  BridgeChartSetup now, {
  ChartKind? kind,
  (String?,)? group,
  (BridgeChartValue, String?)? value,
  List<BridgeFilter>? filters,
  BridgeGroupUnit? unit,
  (BridgeChartEdge?,)? from,
  (BridgeChartEdge?,)? to,
  bool? overTime,
  bool? even,
}) {
  final (measure, field) = value ?? (now.value, now.field);
  return BridgeChartSetup(
    kind: kind ?? now.kind,
    table: now.table,
    page: now.page,
    block: now.block,
    source: now.source,
    group: group == null ? now.group : group.$1,
    value: measure,
    field: field,
    filters: filters ?? now.filters,
    unit: unit ?? now.unit,
    from: from == null ? now.from : from.$1,
    to: to == null ? now.to : to.$1,
    overTime: overTime ?? now.overTime,
    even: even ?? now.even,
  );
}

ChartEdit chartFrom(ChartSourceChoice? source) => (now) {
  final from = BridgeChartSetup(
    kind: now.kind,
    table: source?.table,
    page: source?.page,
    block: source?.block,
    source: source?.source,
    value: .count,
    unit: now.unit,
  );
  return sameSource(from, now) ? now : from;
};

ChartEdit chartAlong(ChartAlong? along) =>
    (now) => switch (along) {
      null => copiedChart(
        now,
        group: (null,),
        from: (null,),
        to: (null,),
        overTime: false,
        even: false,
      ),
      (:final field?, :final unit) => copiedChart(
        now,
        group: (field,),
        unit: unit,
        overTime: false,
        even: false,
      ),
      (field: null, :final unit) => copiedChart(
        now,
        kind: now.overTime ? now.kind : .line,
        group: (null,),
        unit: unit,
        overTime: true,
      ),
    };

ChartAlong? alongOf(BridgeChartSetup setup, List<BridgeField> fields) {
  final unit = setup.unit ?? .month;
  if (setup.overTime) return (field: null, unit: unit);
  final group = fields.byId(setup.group);
  return group?.kind == .date ? (field: group!.id, unit: unit) : null;
}

bool _stored(BridgeField? field) =>
    field == null ||
    switch (field.kind) {
      .formula || .id || .button => false,
      _ => true,
    };

List<BridgeField> chartFilterFields(
  List<BridgeField> fields, {
  required bool overTime,
}) => [
  for (final field in fields)
    if (field.kind.rules.filters.isNotEmpty && (!overTime || _stored(field)))
      field,
];

bool readsOverTime(BridgeChartSetup setup, List<BridgeField> fields) =>
    _stored(fields.byId(setup.field)) &&
    setup.filters.every((filter) => _stored(fields.byId(filter.field)));
