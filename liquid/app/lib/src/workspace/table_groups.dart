import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import '../rust/api/several_rows.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'table_cells.dart';
import 'table_tabs.dart' show copiedTab;
import 'table_view_parts.dart' show touchFirst;

final _iso = DateFormat('yyyy-MM-dd');

String isoDay(DateTime day) => _iso.format(day);

const groupable = {
  BridgeFieldKind.select,
  BridgeFieldKind.checkbox,
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.date,
  BridgeFieldKind.formula,
  BridgeFieldKind.link,
};

List<BridgeField> cardFieldsOf(
  BridgeTab tab,
  List<BridgeField> fields,
  Set<String> exclude,
) {
  final chosen = tab.cards;
  if (chosen == null) {
    return [
      for (final field in fields.besideTitle)
        if (!exclude.contains(field.id)) field,
    ];
  }
  return [for (final id in chosen) ?fields.byId(id)];
}

BridgeGroupUnit groupUnitOf(BridgeTab tab) => tab.groupUnit ?? .month;

String groupUnitName(BridgeGroupUnit unit) => switch (unit) {
  .day => 'Day',
  .week => 'Week',
  .month => 'Month',
};

BridgeFilter groupFilter(
  BridgeField field,
  BridgeCell value,
  BridgeGroupUnit unit,
) {
  if (value.kind == .empty) {
    return BridgeFilter(field: field.id, matches: .empty);
  }
  final start = value.kind == .date
      ? DateTime.tryParse(value.text ?? '')
      : null;
  if (start == null || unit == .day) {
    return BridgeFilter(field: field.id, matches: .is_, value: value);
  }
  final end = unit == .week
      ? DateTime(start.year, start.month, start.day + 6)
      : DateTime(start.year, start.month + 1, 0);
  return BridgeFilter(
    field: field.id,
    matches: .between,
    value: value,
    until: isoDay(end),
  );
}

List<BridgeCell> filledBy(BridgeFilter filter) => switch (filter) {
  BridgeFilter(matches: .is_ || .contains, value: final value?) =>
    value.kind != .checkbox || value.checked ? [value] : const [],
  BridgeFilter(matches: .allOf, value: final value?) => [value],
  BridgeFilter(matches: .anyOf, value: final value?) => [
    for (final option in value.options) textValue(.select, option),
  ],
  _ => const [],
};

bool standsIn(BridgeCell? held, BridgeCell group) => switch (held?.kind) {
  .options || .links => heldValues(group).any(heldValues(held).contains),
  _ => sameGroup(held ?? emptyValue, group),
};

String spreadText(NumberFormat numbers, List<BridgeGroup> groups) {
  var (rows, spread) = (0, 0);
  for (final group in groups) {
    rows += group.count - group.again;
    spread += group.spread;
  }
  return '${numbers.format(rows)} ${rows == 1 ? 'row' : 'rows'}'
      '${spread == 0 ? '' : ', ${numbers.format(spread)} in several columns'}';
}

bool folds(List<BridgeCell> folded, BridgeCell value) =>
    folded.any((known) => sameGroup(known, value));

List<BridgeCell> foldedToggled(List<BridgeCell> folded, BridgeCell value) =>
    folds(folded, value)
    ? [
        for (final known in folded)
          if (!sameGroup(known, value)) known,
      ]
    : [...folded, unnamed(value)];

bool? _emptyGroups(BridgeTab tab, BridgeField field) => tab.emptyGroups
    .where((chosen) => chosen.field == field.id)
    .firstOrNull
    ?.shown;

bool showsEmptyGroups(BridgeTab tab, BridgeField field) =>
    _emptyGroups(tab, field) ?? field.kind != .link;

bool? emptyGroupsUnder(String? search, BridgeTab tab, BridgeField field) {
  final chosen = _emptyGroups(tab, field);
  return search != null && chosen == true ? null : chosen;
}

BridgeTab showingEmptyGroups(BridgeTab tab, String field, bool shown) =>
    copiedTab(
      tab,
      emptyGroups: [
        for (final chosen in tab.emptyGroups)
          if (chosen.field != field) chosen,
        BridgeEmptyGroups(field: field, shown: shown),
      ],
    );

bool hidesGroup(BridgeTab tab, BridgeField field, BridgeCell value) =>
    tab.hidden.any(
      (group) => group.field == field.id && sameGroup(group.value, value),
    ) ||
    tab.layout == .board && folds(tab.folded, value);

List<BridgeGroupsShown> groupsShown(
  BridgeTab tab, {
  required BridgeField? group,
  required List<BridgeGroup> groups,
  required BridgeField? split,
  required List<BridgeGroup> subs,
}) {
  BridgeGroupsShown within(
    BridgeField field,
    List<BridgeGroup> groups,
    bool Function(BridgeCell value) hides,
  ) {
    List<BridgeFilter> filters({required bool hidden}) => [
      for (final group in groups)
        if (hides(group.value) == hidden)
          groupFilter(field, group.value, groupUnitOf(tab)),
    ];
    return BridgeGroupsShown(
      shown: field.several ? filters(hidden: false) : const [],
      hidden: filters(hidden: true),
    );
  }

  return [
    if (group != null)
      within(
        group,
        groups,
        (value) => hidesGroup(tab, group, value) || folds(tab.folded, value),
      ),
    if (split != null)
      within(split, subs, (value) => folds(tab.subFolded, value)),
  ];
}

BridgeTab hidingGroup(
  BridgeTab tab,
  String field,
  BridgeCell value, {
  required bool hidden,
}) => copiedTab(
  tab,
  hidden: [
    for (final group in tab.hidden)
      if (group.field != field || !sameGroup(group.value, value)) group,
    if (hidden) BridgeHiddenGroup(field: field, value: unnamed(value)),
  ],
  folded: !hidden && folds(tab.folded, value)
      ? foldedToggled(tab.folded, value)
      : null,
);

List<BridgeGroup> withTotals(
  List<BridgeGroup> groups,
  List<BridgeGroup> whole,
) {
  final totals = {
    for (final group in whole) groupKey(group.value): group.totals,
  };
  return [
    for (final group in groups)
      BridgeGroup(
        value: group.value,
        count: group.count,
        again: group.again,
        spread: group.spread,
        rows: group.rows,
        totals: totals[groupKey(group.value)] ?? const [],
      ),
  ];
}

int? limitOf(BridgeTab tab, String field, BridgeCell value) => tab.limits
    .where((limit) => limit.field == field && sameGroup(limit.value, value))
    .firstOrNull
    ?.rows;

List<BridgeGroupLimit> limitedTo(
  BridgeTab tab,
  String field,
  BridgeCell value,
  int? rows,
) => [
  for (final limit in tab.limits)
    if (limit.field != field || !sameGroup(limit.value, value)) limit,
  if (rows != null)
    BridgeGroupLimit(field: field, value: unnamed(value), rows: rows),
];

typedef _Segment = ({
  int group,
  int? sub,
  int line,
  int row,
  int count,
  int held,
  bool subtotal,
});

typedef GroupPlace = ({BridgeGroup group, BridgeSubGroup? sub, int count});

class GroupLines(
  final List<BridgeGroup> groups,
  bool Function(BridgeCell value) folded, {
  final bool subtotals = false,
  final List<BridgeSubGroup> subs = const [],
  bool Function(BridgeCell value)? subFolded,
  bool Function(BridgeCell value)? hides,
}) {
  this {
    final split = [for (final _ in groups) <(int sub, int count)>[]];
    for (final (index, sub) in subs.indexed) {
      for (final cell in sub.cells) {
        split[cell.at].add((index, cell.count));
      }
    }
    for (final (index, group) in groups.indexed) {
      total += group.count - group.again;
      if (hides?.call(group.value) ?? false) {
        hidden.add(group);
        continue;
      }
      final shut = folded(group.value);
      final nested = split[index];
      final count = shut || nested.isNotEmpty ? 0 : group.count;
      _add(index, null, count, group.count, subtotal: subtotals && count > 0);
      if (!shut) {
        for (final (at, (sub, count)) in nested.indexed) {
          _add(
            index,
            sub,
            subFolded!(subs[sub].group.value) ? 0 : count,
            count,
            subtotal: subtotals && at == nested.length - 1,
          );
        }
      }
    }
  }

  void _add(
    int group,
    int? sub,
    int count,
    int held, {
    required bool subtotal,
  }) {
    _segments.add((
      group: group,
      sub: sub,
      line: lineCount,
      row: rowCount,
      count: count,
      held: held,
      subtotal: subtotal,
    ));
    lineCount += 1 + count + (subtotal ? 1 : 0);
    rowCount += count;
  }

  final hidden = <BridgeGroup>[];
  final _segments = <_Segment>[];
  int lineCount = 0;
  int rowCount = 0;
  int total = 0;

  int _last(bool Function(_Segment segment) starts) {
    var (low, high) = (0, _segments.length);
    while (low < high) {
      final middle = (low + high) ~/ 2;
      starts(_segments[middle]) ? low = middle + 1 : high = middle;
    }
    return low - 1;
  }

  GroupPlace _place(_Segment segment) => (
    group: groups[segment.group],
    sub: segment.sub == null ? null : subs[segment.sub!],
    count: segment.held,
  );

  ({GroupPlace? head, int? row, int? subtotal}) at(int line) {
    final at = _last((segment) => segment.line <= line);
    if (at < 0) return (head: null, row: null, subtotal: null);
    final segment = _segments[at];
    if (line == segment.line) {
      return (head: _place(segment), row: null, subtotal: null);
    }
    final offset = line - segment.line - 1;
    return segment.subtotal && offset == segment.count
        ? (head: null, row: null, subtotal: segment.group)
        : (head: null, row: segment.row + offset, subtotal: null);
  }

  GroupPlace? groupOf(int row) {
    final at = _last((segment) => segment.row <= row);
    if (at < 0 || row >= rowCount) return null;
    return _place(_segments[at]);
  }

  int lineOf(int row) {
    if (row >= rowCount) return lineCount;
    final segment = _segments[_last((segment) => segment.row <= row)];
    return segment.line + 1 + row - segment.row;
  }

  Iterable<({GroupPlace place, int start, int count})> within(
    int start,
    int limit,
  ) sync* {
    final first = _last((segment) => segment.row <= start);
    for (final segment in _segments.skip(first < 0 ? 0 : first)) {
      if (segment.row >= start + limit) return;
      final from = start > segment.row ? start - segment.row : 0;
      final end = start + limit - segment.row;
      final to = end < segment.count ? end : segment.count;
      if (to > from) {
        yield (place: _place(segment), start: from, count: to - from);
      }
    }
  }
}

String _dayName(String text, DateFormat days, BridgeGroupUnit unit) {
  final day = DateTime.tryParse(text);
  if (day == null) return text;
  return switch (unit) {
    .day => days.format(day),
    .week => 'Week of ${days.format(day)}',
    .month => DateFormat.yMMMM(days.locale).format(day),
  };
}

String groupName(
  BridgeField field,
  BridgeCell value, {
  required DateFormat days,
  required NumberFormat numbers,
  required BridgeGroupUnit unit,
}) => switch (value.kind) {
  .empty => 'No ${field.name}',
  .links => [
    ?value.links.first.shownId,
    titled(value.links.first.name),
  ].join('  '),
  .checkbox => '${field.name}: ${value.checked ? 'Yes' : 'No'}',
  .date => _dayName(value.text ?? '', days, unit),
  .select => titled(field.options.byId(value.text)?.name),
  .number => numberText(numbers, value.number),
  _ => value.text ?? '',
};

class const GroupLabel({
  super.key,
  required final BridgeField field,
  required final BridgeCell value,
  required final DateFormat days,
  required final NumberFormat numbers,
  required final BridgeGroupUnit unit,
  final FontWeight? weight,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget name(Color color) => Text(
      groupName(field, value, days: days, numbers: numbers, unit: unit),
      maxLines: 1,
      overflow: .ellipsis,
      style: compactStyle(color, weight),
    );
    return switch (value.kind) {
      .empty => name(ws.textFaint),
      .links || .date => name(ws.text),
      .checkbox => Row(
        mainAxisSize: .min,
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

class const GroupHeader({
  super.key,
  required final Widget label,
  required final int count,
  required final bool folded,
  required final VoidCallback onToggle,
  required final NumberFormat numbers,
  final String? note,
  final bool nested = false,
  final VoidCallback? onHide,
}) extends StatefulWidget {
  @override
  State<GroupHeader> createState() => _GroupHeaderState();
}

class _GroupHeaderState() extends State<GroupHeader> {
  bool _hovered = false;
  bool _focused = false;

  Widget _hide(VoidCallback onHide) => Semantics(
    button: true,
    label: 'Hide group',
    child: Tooltip(
      message: 'Hide group',
      excludeFromSemantics: true,
      child: InkWell(
        key: const Key('hide group'),
        borderRadius: .circular(WsMetrics.radius),
        onFocusChange: (focused) => setState(() => _focused = focused),
        onTap: onHide,
        child: SizedBox.square(
          dimension: 24,
          child: Icon(
            LucideIcons.eyeOff,
            size: 14,
            color: _hovered || _focused || touchFirst
                ? context.ws.textMuted
                : const Color(0x00000000),
          ),
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final GroupHeader(
      :label,
      :count,
      :folded,
      :onToggle,
      :numbers,
      :note,
      :nested,
      :onHide,
    ) = widget;
    final line = Container(
      key: Key(nested ? 'sub-group header' : 'group header'),
      height: WsMetrics.rowTable,
      padding: .only(
        left: nested ? WsMetrics.space6 : WsMetrics.space2,
        right: WsMetrics.space2,
      ),
      decoration: ruledBox(ws, ws.card),
      child: Row(
        children: [
          Semantics(
            button: true,
            label: folded ? 'Unfold the group' : 'Fold the group',
            child: GestureDetector(
              key: const Key('fold group'),
              behavior: .opaque,
              onTap: onToggle,
              child: Padding(
                padding: const .all(WsMetrics.space1),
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
          if (note != null) ...[
            const SizedBox(width: WsMetrics.space3),
            Flexible(
              child: Text(
                note,
                maxLines: 1,
                overflow: .ellipsis,
                style: compactStyle(ws.textMuted),
              ),
            ),
          ],
          if (onHide != null) ...[
            const SizedBox(width: WsMetrics.space2),
            _hide(onHide),
          ],
        ],
      ),
    );
    return onHide == null
        ? line
        : MouseRegion(
            onEnter: (_) => setState(() => _hovered = true),
            onExit: (_) => setState(() => _hovered = false),
            child: line,
          );
  }
}

class const HiddenGroup({
  super.key,
  required final BridgeField field,
  required final BridgeGroup group,
  required final DateFormat days,
  required final NumberFormat numbers,
  required final BridgeGroupUnit unit,
  required final String tooltip,
  required final VoidCallback onShow,
  final bool over = false,
  final String? refused,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Tooltip(
      message: tooltip,
      child: InkWell(
        borderRadius: .circular(WsMetrics.radius),
        onTap: onShow,
        child: Container(
          height: 28,
          decoration: over ? roundedBox(ws.accentSubtle) : null,
          child: Row(
            mainAxisSize: .min,
            children: [
              Icon(LucideIcons.eyeOff, size: 14, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space2),
              Flexible(
                child: GroupLabel(
                  field: field,
                  value: group.value,
                  days: days,
                  numbers: numbers,
                  unit: unit,
                ),
              ),
              const SizedBox(width: WsMetrics.space2),
              if (refused case final refused?)
                Flexible(
                  child: Text(
                    refused,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: compactStyle(ws.textMuted),
                  ),
                )
              else
                Text(
                  numbers.format(group.count),
                  style: compactStyle(ws.textFaint),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
