import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef AskChoice = ({
  Key? row,
  String label,
  String? meaning,
  bool chosen,
  VoidCallback onTap,
});

class const AskChoices({
  super.key,
  required final String label,
  required final List<AskChoice> choices,
  final bool multi = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: label,
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: 2,
      children: [
        for (final (index, choice) in choices.indexed)
          _Choice(
            key: choice.row,
            choice,
            multi: multi,
            digit: choice.row != null && index < 9 ? index + 1 : null,
          ),
      ],
    ),
  );
}

class const _Choice(
  final AskChoice choice, {
  super.key,
  required final bool multi,
  required final int? digit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (row: _, :label, :meaning, :chosen, :onTap) = choice;
    return Semantics(
      button: true,
      inMutuallyExclusiveGroup: !multi,
      checked: chosen,
      child: InkWell(
        onTap: onTap,
        hoverColor: ws.hover,
        borderRadius: .circular(WsMetrics.radius),
        child: Container(
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: roundedBox(chosen ? ws.selected : null),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Container(
                width: WsMetrics.iconMd,
                height: WsMetrics.iconMd,
                decoration: BoxDecoration(
                  shape: multi ? .rectangle : .circle,
                  borderRadius: multi ? .circular(3) : null,
                  color: chosen ? ws.accent : null,
                  border: .all(color: chosen ? ws.accent : ws.borderStrong),
                ),
                child: !chosen
                    ? null
                    : multi
                    ? Icon(LucideIcons.check, size: 12, color: ws.onAccent)
                    : Center(child: ColourDot(ws.onAccent, size: 6)),
              ),
              Expanded(
                child: Wrap(
                  spacing: WsMetrics.space3,
                  children: [
                    Text(label, style: compactStyle(ws.text, .w500)),
                    if (meaning case final meaning?
                        when meaning.isNotEmpty && meaning != label)
                      Text(meaning, style: compactStyle(ws.textMuted)),
                  ],
                ),
              ),
              if (digit case final digit?)
                ExcludeSemantics(
                  child: Container(
                    width: 20,
                    height: 20,
                    alignment: .center,
                    decoration: roundedBox(ws.recess),
                    child: Text('$digit', style: captionStyle(ws.textMuted)),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
