import 'package:flutter/material.dart';

import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'session_card_rows.dart';

/// T3's Project scripts, by name. T3 runs a script in its own terminal, so Liquid lists them
/// without a Run action.
class ProjectScriptsSection extends StatelessWidget {
  const ProjectScriptsSection({
    super.key,
    required this.scripts,
    required this.divided,
  });

  final List<BridgeProjectScript> scripts;
  final bool divided;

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
          ],
        ),
    ],
  );
}
