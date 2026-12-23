import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const PageNotice(final String text, {super.key, final TextAlign? align})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const .all(WsMetrics.space4),
      child: Text(
        text,
        textAlign: align,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}

class const TitledNotice({
  super.key,
  required final String title,
  required final String detail,
  final IconData? icon,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Padding(
        padding: const .all(WsMetrics.space4),
        child: Column(
          mainAxisSize: .min,
          spacing: WsMetrics.space2,
          children: [
            if (icon case final icon?)
              Container(
                width: 36,
                height: 36,
                decoration: roundedBox(ws.surface),
                child: Icon(icon, size: 18, color: ws.textMuted),
              ),
            Text(
              title,
              style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
            ),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 360),
              child: Text(
                detail,
                textAlign: .center,
                style: TextStyle(color: ws.textMuted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
