import 'package:flutter/material.dart';

import '../controls.dart';
import '../editing/spell_checker.dart';
import '../setting_text.dart';
import 'host_settings_pane.dart';

const spellingText = SettingText(
  'Check spelling while typing',
  'Marks unknown words in Pages, comments and messages. '
      'The system checks them on this device.',
);

class const SpellingSettings({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: checker,
    builder: (context, _) => checker.languages.isEmpty
        ? checker.install == null
              ? const SizedBox.shrink()
              : SettingRow(title: 'Spelling', description: checker.install!)
        : Column(
            children: [
              SettingRow.text(
                spellingText,
                control: SettingSwitch(
                  value: checker.enabled,
                  onChanged: checker.enable,
                ),
              ),
              SettingRow(
                title: 'Languages',
                description: checker.preferred.isEmpty
                    ? 'Choose spelling languages in system settings.'
                    : '${checker.preferred.values.join(', ')}. They come from the system.',
                control: checker.install == null
                    ? GhostButton(
                        label: 'Open system settings',
                        onPressed: checker.open,
                      )
                    : null,
              ),
            ],
          ),
  );
}
