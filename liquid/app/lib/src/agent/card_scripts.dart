import 'package:flutter/material.dart';

import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'session_card_rows.dart';

class const ProjectScriptsSection({
  super.key,
  required final List<BridgeProjectScript> scripts,
  required final bool divided,
  required final ValueChanged<BridgeProjectScript> onRun,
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
            Flexible(
              child: Text(script.name, maxLines: 1, overflow: .ellipsis),
            ),
            IconButton(
              key: Key('run ${script.id}'),
              tooltip: 'Run ${script.name}',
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
