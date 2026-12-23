import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';

class const AppErrorView({super.key, required final String message})
    extends StatelessWidget {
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
            Icon(
              LucideIcons.triangleAlert,
              size: WsMetrics.iconSm,
              color: ws.danger,
            ),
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
      ],
    );
  }
}
