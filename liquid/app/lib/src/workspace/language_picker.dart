import 'package:flutter/material.dart';

import '../menu.dart';
import '../search_menu.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const codeLanguages = [
  ('', 'Plain text'),
  ('bash', 'Bash'),
  ('c', 'C'),
  ('cpp', 'C++'),
  ('csharp', 'C#'),
  ('css', 'CSS'),
  ('dart', 'Dart'),
  ('go', 'Go'),
  ('html', 'HTML'),
  ('java', 'Java'),
  ('javascript', 'JavaScript'),
  ('json', 'JSON'),
  ('kotlin', 'Kotlin'),
  ('markdown', 'Markdown'),
  ('python', 'Python'),
  ('ruby', 'Ruby'),
  ('rust', 'Rust'),
  ('sql', 'SQL'),
  ('swift', 'Swift'),
  ('toml', 'TOML'),
  ('typescript', 'TypeScript'),
  ('yaml', 'YAML'),
];

String languageLabel(String language) =>
    codeLanguages.where((known) => known.$1 == language).firstOrNull?.$2 ??
    language;

class const LanguagePicker({
  super.key,
  required final String language,
  required final ValueChanged<String> onChosen,
  required final FocusNode? Function() returnTo,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final label = languageLabel(language);
    return MenuButton<void>(
      width: 240,
      returnTo: returnTo,
      trigger: (open) => Semantics(
        button: true,
        label: 'Code language: $label',
        onTap: open,
        child: ExcludeSemantics(
          child: MouseRegion(
            cursor: SystemMouseCursors.click,
            child: GestureDetector(
              key: const Key('code language'),
              onTap: open,
              child: Text(
                label,
                style: compactStyle(context.ws.text, WsMetrics.fwSemibold),
              ),
            ),
          ),
        ),
      ),
      panel: (
        height: 360,
        build: (hide) => SearchMenu(
          key: const Key('language picker'),
          searchKey: const Key('language search'),
          hint: 'Search languages',
          onClose: hide,
          find: (typed) {
            final words = searchWords(typed);
            return Found([
              for (final (id, label) in codeLanguages)
                if (holdsWords(label, words))
                  MenuRow(
                    label: label,
                    checked: id == language,
                    onTap: () {
                      hide();
                      if (id != language) onChosen(id);
                    },
                  ),
            ]);
          },
        ),
      ),
    );
  }
}
