import 'package:flutter/material.dart';

import '../controls.dart';
import '../hidden_characters.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'session_card_rows.dart';

class const ProjectScriptsSection({
  super.key,
  required final List<ProjectScript> scripts,
  required final bool divided,
  required final ValueChanged<ProjectScript> onRun,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CardSection(
    divided: divided,
    children: [
      const CardHeading(title: 'Project scripts'),
      for (final script in scripts)
        CardRow(
          children: [
            Icon(
              script.icon == 'configure'
                  ? LucideIcons.settings
                  : LucideIcons.play,
              size: 16,
              color: context.ws.textFaint,
            ),
            Flexible(child: OneLine(escapeHidden(script.name), null)),
            IconButton(
              key: Key('run ${script.id}'),
              tooltip: 'Run ${escapeHidden(script.name)}',
              icon: Icon(
                LucideIcons.play,
                size: 16,
                color: context.ws.textMuted,
              ),
              constraints: const .tightFor(width: 28, height: 28),
              padding: .zero,
              onPressed: () => onRun(script),
            ),
          ],
        ),
    ],
  );
}
