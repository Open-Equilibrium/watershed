import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'table_cells.dart';
import 'table_tabs.dart';

final _iso = DateFormat('yyyy-MM-dd');

String isoDay(DateTime day) => _iso.format(day);

const groupable = {
  BridgeFieldKind.select,
  BridgeFieldKind.checkbox,
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.date,
  BridgeFieldKind.formula,
};

List<BridgeField> cardFieldsOf(
  BridgeTab tab,
  List<BridgeField> fields,
  String? exclude,
) {
  final chosen = tab.cards;
  if (chosen == null) {
    return [
      for (final field in fields.skip(1))
        if (field.id != exclude) field,
    ];
  }
  return [for (final id in chosen) ?fields.byId(id)];
}

BridgeGroupUnit groupUnitOf(BridgeTab tab) =>
    tab.groupUnit ?? BridgeGroupUnit.month;

String groupUnitName(BridgeGroupUnit unit) => switch (unit) {
  BridgeGroupUnit.day => 'Day',
  BridgeGroupUnit.week => 'Week',
  BridgeGroupUnit.month => 'Month',
};

BridgeFilter groupFilter(
  BridgeField field,
  BridgeCell value,
  BridgeGroupUnit unit,
) {
  if (value.kind == BridgeCellKind.empty) {
    return BridgeFilter(field: field.id, matches: BridgeMatch.empty);
  }
  final start = value.kind == BridgeCellKind.date
      ? DateTime.tryParse(value.text ?? '')
      : null;
  if (start == null || unit == BridgeGroupUnit.day) {
    return BridgeFilter(
      field: field.id,
      matches: BridgeMatch.is_,
      value: value,
    );
  }
  final end = unit == BridgeGroupUnit.week
      ? DateTime(start.year, start.month, start.day + 6)
      : DateTime(start.year, start.month + 1, 0);
  return BridgeFilter(
    field: field.id,
    matches: BridgeMatch.between,
    value: value,
    until: isoDay(end),
  );
}

List<BridgeCell> filledBy(BridgeFilter filter) => switch (filter) {
  BridgeFilter(
    matches: BridgeMatch.is_ || BridgeMatch.contains,
    value: final value?,
  ) =>
    value.kind != BridgeCellKind.checkbox || value.checked ? [value] : const [],
  BridgeFilter(matches: BridgeMatch.allOf, value: final value?) => [value],
  BridgeFilter(matches: BridgeMatch.anyOf, value: final value?) => [
    for (final option in value.options)
      textValue(BridgeCellKind.select, option),
  ],
  _ => const [],
};

bool standsIn(BridgeCell? held, BridgeCell group) =>
    held?.kind == BridgeCellKind.options
    ? held!.options.contains(group.text)
    : sameGroup(held ?? emptyValue, group);

String spreadText(NumberFormat numbers, List<BridgeGroup> groups) {
  var (rows, spread) = (0, 0);
  for (final group in groups) {
    rows += group.count - group.again;
    spread += group.spread;
  }
  return '${numbers.format(rows)} ${rows == 1 ? 'row' : 'rows'}'
      '${spread == 0 ? '' : ', ${numbers.format(spread)} in several columns'}';
}

bool folds(BridgeTab tab, BridgeCell value) =>
    tab.folded.any((folded) => sameGroup(folded, value));

List<BridgeCell> foldedToggled(BridgeTab tab, BridgeCell value) =>
    folds(tab, value)
    ? [
        for (final folded in tab.folded)
          if (!sameGroup(folded, value)) folded,
      ]
    : [...tab.folded, value];

class GroupLines {
  GroupLines(
    this.groups,
    bool Function(BridgeCell value) folded, {
    this.subtotals = false,
  }) {
    var row = 0;
    var line = 0;
    for (final (index, group) in groups.indexed) {
      final shut = folded(group.value);
      final count = shut ? 0 : group.count;
      final subtotal = subtotals && count > 0;
      _segments.add((
        group: index,
        line: line,
        row: row,
        count: count,
        subtotal: subtotal,
      ));
      line += 1 + count + (subtotal ? 1 : 0);
      row += count;
      _total += group.count - group.again;
    }
    lineCount = line;
    rowCount = row;
  }

  final List<BridgeGroup> groups;
  final bool subtotals;
  final _segments =
      <({int group, int line, int row, int count, bool subtotal})>[];
  late final int lineCount;
  late final int rowCount;
  int _total = 0;

  int get total => _total;

  ({int? group, int? row, int? subtotal}) at(int line) {
    for (final segment in _segments.reversed) {
      if (line < segment.line) continue;
      final offset = line - segment.line - 1;
      if (line == segment.line) {
        return (group: segment.group, row: null, subtotal: null);
      }
      if (segment.subtotal && offset == segment.count) {
        return (group: null, row: null, subtotal: segment.group);
      }
      return (group: null, row: segment.row + offset, subtotal: null);
    }
    return (group: null, row: null, subtotal: null);
  }

  BridgeGroup? groupOf(int row) {
    for (final segment in _segments) {
      if (row >= segment.row && row < segment.row + segment.count) {
        return groups[segment.group];
      }
    }
    return null;
  }

  int lineOf(int row) {
    for (final segment in _segments) {
      if (row < segment.row + segment.count) {
        return segment.line + 1 + row - segment.row;
      }
    }
    return lineCount;
  }

  Iterable<({BridgeGroup group, int start, int count})> within(
    int start,
    int limit,
  ) sync* {
    for (final segment in _segments) {
      final from = start > segment.row ? start - segment.row : 0;
      final end = start + limit - segment.row;
      final to = end < segment.count ? end : segment.count;
      if (to > from) {
        yield (group: groups[segment.group], start: from, count: to - from);
      }
    }
  }
}

class GroupLabel extends StatelessWidget {
  const GroupLabel({
    super.key,
    required this.field,
    required this.value,
    required this.days,
    required this.numbers,
    required this.unit,
  });

  final BridgeField field;
  final BridgeCell value;
  final DateFormat days;
  final NumberFormat numbers;
  final BridgeGroupUnit unit;

  String _dateLabel(String text) {
    final day = DateTime.tryParse(text);
    if (day == null) return text;
    return switch (unit) {
      BridgeGroupUnit.day => days.format(day),
      BridgeGroupUnit.week => 'Week of ${days.format(day)}',
      BridgeGroupUnit.month => DateFormat.yMMMM(days.locale).format(day),
    };
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return switch (value.kind) {
      BridgeCellKind.empty => Text(
        'No ${field.name}',
        style: compactStyle(ws.textFaint),
      ),
      BridgeCellKind.checkbox => Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          CellView(
            cell: value,
            kind: field.kind,
            options: const {},
            numbers: numbers,
            days: days,
          ),
          const SizedBox(width: WsMetrics.space2),
          Text(field.name, style: compactStyle(ws.textMuted)),
        ],
      ),
      BridgeCellKind.date => Text(
        _dateLabel(value.text ?? ''),
        style: compactStyle(ws.text),
      ),
      _ => CellView(
        cell: value,
        kind: field.kind,
        options: {for (final option in field.options) option.id: option},
        numbers: numbers,
        days: days,
      ),
    };
  }
}

class GroupHeader extends StatelessWidget {
  const GroupHeader({
    super.key,
    required this.label,
    required this.count,
    required this.folded,
    required this.onToggle,
    required this.numbers,
    this.note,
  });

  final String? note;
  final Widget label;
  final int count;
  final bool folded;
  final VoidCallback onToggle;
  final NumberFormat numbers;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      key: const Key('group header'),
      height: WsMetrics.rowTable,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: ruledBox(ws, ws.card),
      child: Row(
        children: [
          Semantics(
            button: true,
            label: folded ? 'Unfold the group' : 'Fold the group',
            child: GestureDetector(
              key: const Key('fold group'),
              behavior: HitTestBehavior.opaque,
              onTap: onToggle,
              child: Padding(
                padding: const EdgeInsets.all(WsMetrics.space1),
                child: Icon(
                  folded ? LucideIcons.chevronRight : LucideIcons.chevronDown,
                  size: 14,
                  color: ws.textFaint,
                ),
              ),
            ),
          ),
          const SizedBox(width: WsMetrics.space1),
          Flexible(child: label),
          const SizedBox(width: WsMetrics.space2),
          Text(numbers.format(count), style: compactStyle(ws.textFaint)),
          if (note case final note?) ...[
            const SizedBox(width: WsMetrics.space3),
            Flexible(
              child: Text(
                note,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: compactStyle(ws.textMuted),
              ),
            ),
          ],
        ],
      ),
    );
  }
}
