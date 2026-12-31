import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../search_menu.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/theme.dart';

class const FontMenu({
  super.key,
  required final String title,
  required final List<String> families,
  required final String value,
  required final String standard,
  required final ValueChanged<String> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final shown = value.isEmpty ? standard : value;
    return MenuButton<void>(
      end: true,
      trigger: (open) => SecondaryButton(
        label: shown,
        semanticsLabel: '$title: $shown',
        onPressed: open,
      ),
      panel: (
        height: 336,
        build: (hide) {
          MenuRow row(String family, String label, {Widget? trailing}) =>
              .custom(
                label: label,
                checked: family == value,
                trailing: trailing,
                onTap: () {
                  hide();
                  onChanged(family);
                },
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: uiStyle(context.ws.text)
                      .copyWith(fontFamily: family.isEmpty ? null : family),
                ),
              );
          return SearchMenu(
            searchKey: const Key('font search'),
            hint: 'Search fonts…',
            onClose: hide,
            find: (typed) {
              final words = searchWords(typed);
              return Found([
                if (holdsWords('$standard default', words))
                  row(
                    '',
                    standard,
                    trailing: Text(
                      'default',
                      style: smallStyle(context.ws.textFaint),
                    ),
                  ),
                for (final family in families)
                  if (holdsWords(family, words)) row(family, family),
              ]);
            },
          );
        },
      ),
    );
  }
}
