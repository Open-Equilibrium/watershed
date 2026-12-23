import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/database.dart';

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

class const TotalMenu({
  super.key,
  required final bool numeric,
  required final BridgeTotal? chosen,
  required final ValueChanged<BridgeTotal?> onPick,
  final bool formula = true,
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
