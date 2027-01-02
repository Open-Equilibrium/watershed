import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../menu.dart';
import '../rust/api/database.dart';
import 'field_rules.dart';
import 'table_cells.dart' show fieldNumberText;
import 'joined_data.dart' show tableColumn;

String totalName(BridgeTotal total) => switch (total) {
  .sum => 'Sum',
  .average => 'Average',
  .count => 'Count',
  .min => 'Min',
  .max => 'Max',
  .empty => 'Empty',
  .filled => 'Filled',
  .formula => 'Formula',
};

bool calculable(BridgeField field) =>
    field.kind.rules.totalled && field.id != tableColumn;

bool numericField(BridgeField field) =>
    field.kind == .number || field.kind == .formula;

String totalText(
  BridgeField field,
  BridgeTotal total,
  BridgeComputed? value,
  NumberFormat numbers, {
  required bool mixesCurrencies,
}) => switch (value) {
  null || BridgeComputed(kind: .blank)
      when mixesCurrencies &&
          (total == .sum ||
              total == .average ||
              total == .min ||
              total == .max) =>
    'Several currencies',
  null => '',
  BridgeComputed(kind: .number) => fieldNumberText(
    total == .count || total == .empty || total == .filled
        ? null
        : field.format,
    numbers,
    value.number,
    computed: true,
  ),
  _ => value.value,
};

class const TotalMenu({
  super.key,
  required final bool numeric,
  required final BridgeTotal? chosen,
  required final ValueChanged<BridgeTotal?> onPick,
  final bool formula = true,
  final String? heading,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final choices = <BridgeTotal?>[
      null,
      for (final total in BridgeTotal.values)
        if (numeric ||
            total == BridgeTotal.count ||
            total == BridgeTotal.empty ||
            total == BridgeTotal.filled ||
            total == BridgeTotal.formula)
          if (formula || total != BridgeTotal.formula) total,
    ];
    return Menu(
      key: const Key('total menu'),
      width: 180,
      entries: [
        if (heading case final heading?) MenuHeading(heading),
        for (final total in choices)
          MenuRow(
            label: total == null ? 'None' : totalName(total),
            checked: total == chosen,
            onTap: () => onPick(total),
          ),
      ],
    );
  }
}
