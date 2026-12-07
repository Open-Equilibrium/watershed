import 'package:flutter/material.dart';

import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'session_card_rows.dart';

/// T3's Project scripts, by name, each with Run; Run starts the script in a terminal of the thread,
/// as T3 Code does.
class ProjectScriptsSection extends StatelessWidget {
  const ProjectScriptsSection({
    super.key,
    required this.scripts,
    required this.divided,
    required this.onRun,
  });

  final List<BridgeProjectScript> scripts;
  final bool divided;
  final ValueChanged<BridgeProjectScript> onRun;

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
              child: Text(
                script.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            IconButton(
              key: Key('run ${script.id}'),
              tooltip: 'Run ${script.name}',
              icon: Icon(
                LucideIcons.play,
                size: 16,
                color: context.ws.textMuted,
              ),
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
              padding: EdgeInsets.zero,
              onPressed: () => onRun(script),
            ),
          ],
        ),
    ],
  );
}
