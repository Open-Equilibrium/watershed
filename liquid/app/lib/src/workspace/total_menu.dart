import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/database.dart';

String totalName(BridgeTotal total) => switch (total) {
  BridgeTotal.sum => 'Sum',
  BridgeTotal.average => 'Average',
  BridgeTotal.count => 'Count',
  BridgeTotal.min => 'Min',
  BridgeTotal.max => 'Max',
  BridgeTotal.empty => 'Empty',
  BridgeTotal.filled => 'Filled',
  BridgeTotal.formula => 'Formula',
};

bool sameTotals(List<BridgeFieldTotal> a, List<BridgeFieldTotal> b) =>
    a.length == b.length &&
    [for (final (at, total) in a.indexed) total == b[at]].every((same) => same);

class TotalMenu extends StatelessWidget {
  const TotalMenu({
    super.key,
    required this.numeric,
    required this.chosen,
    required this.onPick,
  });

  final bool numeric;
  final BridgeTotal? chosen;
  final ValueChanged<BridgeTotal?> onPick;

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
          total,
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
