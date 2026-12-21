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
