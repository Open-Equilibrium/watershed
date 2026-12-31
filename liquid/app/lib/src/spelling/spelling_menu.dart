import 'package:flutter/widgets.dart';

import '../editing/spell_checker.dart';
import '../menu.dart';
import '../theme/icons.dart';

List<MenuEntry> spellingMenu(String? language, ValueChanged<String?> write) => [
  if (checker.enabled ||
      checker.languages.isEmpty && checker.install != null) ...[
    MenuRow.submenu(
      label: 'Spelling',
      icon: LucideIcons.spellCheck,
      submenu: [
        if (checker.languages.isEmpty)
          MenuRow(label: checker.install!, wrap: true)
        else
          for (final MapEntry(:key, :value) in <String?, String>{
            null: 'Automatic',
            'off': 'Off',
            ...checker.preferred,
            if (language != null && language != 'off')
              language: checker.languages[language] ?? language,
          }.entries)
            MenuRow(
              label: value,
              checked: key == language,
              onTap: () => write(key),
            ),
      ],
    ),
    const MenuDivider(),
  ],
];

class const PageLanguage({
  super.key,
  required final String? language,
  required final Future<bool> Function(
    int from,
    String? language,
    bool Function() current,
  )
  next,
  required super.child,
}) extends InheritedWidget {
  @override
  bool updateShouldNotify(PageLanguage oldWidget) =>
      language != oldWidget.language;
}
