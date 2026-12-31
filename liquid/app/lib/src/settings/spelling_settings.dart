import 'package:flutter/material.dart';

import '../controls.dart';
import '../editing/spell_checker.dart';
import 'host_settings_pane.dart';

class const SpellingSettings({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: checker,
    builder: (context, _) => checker.languages.isEmpty
        ? const SizedBox.shrink()
        : Column(
            children: [
              switchSetting(
                const SettingText(
                  'Check spelling while typing',
                  'Marks unknown words in Pages, comments and messages. The system checks them on this device.',
                ),
                value: checker.enabled,
                onChanged: checker.enable,
              ),
              SettingRow(
                title: 'Languages',
                description: checker.preferred.isEmpty
                    ? 'Choose spelling languages in system settings.'
                    : '${checker.preferred.values.join(', ')}. They come from the system.',
                control: GhostButton(
                  label: 'Open system settings',
                  onPressed: checker.open,
                ),
              ),
            ],
          ),
  );
}
