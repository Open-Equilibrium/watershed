import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class PageNotice extends StatelessWidget {
  const PageNotice(this.text, {super.key, this.align});

  final String text;
  final TextAlign? align;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(
        text,
        textAlign: align,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}

class TitledNotice extends StatelessWidget {
  const TitledNotice({
    super.key,
    required this.title,
    required this.detail,
    this.icon,
  });

  final String title;
  final String detail;
  final IconData? icon;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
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
                textAlign: TextAlign.center,
                style: TextStyle(color: ws.textMuted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
