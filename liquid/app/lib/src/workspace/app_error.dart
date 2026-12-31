import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';

class const AppErrorView({
  super.key,
  required final String message,
  final VoidCallback? onAgain,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space2,
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            SmallIcon(LucideIcons.triangleAlert, ws.danger),
            Text(
              'This App could not run.',
              style: appType(
                WsMetrics.fsUi,
                WsMetrics.lhUi,
                color: ws.danger,
                weight: WsMetrics.fwMedium,
              ),
            ),
          ],
        ),
        Text(
          '“$message”',
          style: appType(
            WsMetrics.fsSmall,
            WsMetrics.lhSmall,
            color: ws.textMuted,
          ),
        ),
        if (onAgain case final again?)
          SecondaryButton(label: 'Start again', onPressed: again),
      ],
    );
  }
}
