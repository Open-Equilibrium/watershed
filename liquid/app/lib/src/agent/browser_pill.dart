import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const BrowserPill({
  super.key,
  required final String text,
  required final double fontSize,
  required final double radius,
  final bool tabular = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: ws.surface,
        borderRadius: .circular(radius),
        border: .all(color: ws.border),
        boxShadow: ws.shadow,
      ),
      child: Padding(
        padding: const .symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space1,
        ),
        child: Text(
          text,
          style: TextStyle(
            fontSize: fontSize,
            fontWeight: WsMetrics.fwMedium,
            fontFeatures: tabular ? const [.tabularFigures()] : null,
            color: ws.text,
          ),
        ),
      ),
    );
  }
}
