import 'package:flutter/material.dart';

import '../session/assistant_citation.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class CitationChip extends StatelessWidget {
  const CitationChip(this.cite, {super.key});

  final AssistantCitation cite;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space1,
      ),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Text(
        cite.label,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
      ),
    );
  }
}
