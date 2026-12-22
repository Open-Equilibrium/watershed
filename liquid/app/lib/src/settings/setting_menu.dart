import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';

class SettingMenu extends StatelessWidget {
  const SettingMenu({
    super.key,
    required this.title,
    required this.shown,
    required this.entries,
    this.disabledReason,
  });

  final String title;
  final String shown;
  final String? disabledReason;
  final List<MenuEntry> Function(ValueChanged<VoidCallback> choose) entries;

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
