import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';

class const SettingMenu({
  super.key,
  required final String title,
  required final String shown,
  required final List<MenuEntry> Function(ValueChanged<VoidCallback> choose)
  entries,
  final String? disabledReason,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MenuButton<VoidCallback>(
    width: 240,
    end: true,
    fromChecked: true,
    enabled: disabledReason == null,
    entries: entries,
    onSelected: (change) => change(),
    trigger: (open) => SecondaryButton(
      focusable: true,
      label: shown,
      semanticsLabel: '$title: $shown',
      onPressed: open,
      disabledReason: disabledReason,
    ),
  );
}
