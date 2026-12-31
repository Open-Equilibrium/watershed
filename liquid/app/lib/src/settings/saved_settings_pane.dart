import 'package:flutter/material.dart';

import '../settings_file.dart';
import 'host_settings_pane.dart';
import 'setting_list.dart';

class const SavedSettingsPane<T>({
  super.key,
  required final String title,
  required final SavedSettings<T> settings,
  required final T standard,
  required final List<SettingGroup<T, T>> groups,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) => SettingsPane(
      title: title,
      children: [
        groups.column(settings.value, standard, (next) {
          settings.change(next);
        }),
      ],
    ),
  );
}
