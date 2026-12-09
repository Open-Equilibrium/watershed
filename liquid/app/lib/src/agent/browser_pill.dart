import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class BrowserPill extends StatelessWidget {
  const BrowserPill({
    super.key,
    required this.text,
    required this.fontSize,
    required this.radius,
    this.tabular = false,
  });

  final String text;
  final double fontSize;
  final double radius;
  final bool tabular;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: ws.surface,
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(color: ws.border),
        boxShadow: ws.shadow,
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space1,
        ),
        child: Text(
          text,
          style: TextStyle(
            fontSize: fontSize,
            fontWeight: WsMetrics.fwMedium,
            fontFeatures: tabular ? const [FontFeature.tabularFigures()] : null,
            color: ws.text,
          ),
        ),
      ),
    );
  }
}
