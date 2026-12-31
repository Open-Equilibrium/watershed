import 'package:flutter/material.dart';

import 'host_settings_pane.dart';

class const NumberField({
  super.key,
  required final int value,
  final int min = 0,
  final bool commitOnBlur = false,
  required final int max,
  required final ValueChanged<int> onCommit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CommitTextField(
    value: '$value',
    width: 72,
    number: true,
    commitOnBlur: commitOnBlur,
    dense: false,
    validate: (text) => switch (int.tryParse(text)) {
      final typed? when typed >= min && typed <= max => null,
      _ => 'Enter a number from $min to $max',
    },
    onCommit: (text) => onCommit(int.parse(text)),
  );
}
