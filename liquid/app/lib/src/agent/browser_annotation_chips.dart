import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _labelMax = 48;

String browserAnnotationLabel(BridgePreviewAnnotation annotation) {
  final comment = annotation.comment.trim().replaceAll(RegExp(r'\s+'), ' ');
  if (comment.isNotEmpty) {
    if (comment.length <= _labelMax) return comment;
    return '${String.fromCharCodes(comment.runes.take(_labelMax - 1))}…';
  }
  final title = annotation.pageTitle?.trim();
  return title == null || title.isEmpty ? 'Preview annotation' : title;
}

class BrowserAnnotationChips extends StatelessWidget {
  const BrowserAnnotationChips({
    super.key,
    required this.annotations,
    required this.onRemove,
  });

  final List<BridgePreviewAnnotation> annotations;
  final ValueChanged<BridgePreviewAnnotation> onRemove;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      children: [
        for (final annotation in annotations)
          Container(
            padding: const EdgeInsets.only(left: WsMetrics.space3),
            decoration: BoxDecoration(
              color: ws.subtle,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(browserAnnotationLabel(annotation)),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Remove ${browserAnnotationLabel(annotation)}',
                  onPressed: () => onRemove(annotation),
                ),
              ],
            ),
          ),
      ],
    );
  }
}
