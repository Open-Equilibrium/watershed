import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class GitScopeNotice extends StatelessWidget {
  const GitScopeNotice({super.key, required this.title, required this.detail});

  final String title;
  final String detail;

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
