import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const whenNeeded = 'Agent uses it when needed';

String calledWith(String name) =>
    'I call it with /${name.isEmpty ? 'name' : name}';

class HowUsed extends StatelessWidget {
  const HowUsed({
    super.key,
    required this.name,
    required this.byName,
    required this.onChanged,
  });

  final String name;
  final bool byName;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => RadioGroup<bool>(
    groupValue: byName,
    onChanged: (value) => onChanged(value!),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space1,
      children: [
        _option(
          context,
          false,
          whenNeeded,
          'Agents read its description and load it when a task fits.',
        ),
        _option(
          context,
          true,
          calledWith(name),
          'Only you call it, by typing /${name.isEmpty ? 'name' : name}. '
          'Agents don’t load it on their own.',
        ),
      ],
    ),
  );

  Widget _option(BuildContext context, bool value, String label, String hint) {
    final ws = context.ws;
    return MergeSemantics(
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => onChanged(value),
          child: Container(
            padding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space2,
              vertical: WsMetrics.space2,
            ),
            decoration: BoxDecoration(
              color: value == byName ? ws.accentSubtle : null,
              borderRadius: BorderRadius.circular(WsMetrics.radius),
            ),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space2,
              children: [
                SizedBox(
                  width: 20,
                  height: WsMetrics.lhUi,
                  child: Radio<bool>(
                    key: Key('how used $value'),
                    value: value,
                    materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    visualDensity: VisualDensity.compact,
                    activeColor: ws.accent,
                    fillColor: value == byName
                        ? null
                        : WidgetStatePropertyAll(ws.textMuted),
                  ),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        label,
                        style: TextStyle(
                          fontSize: WsMetrics.fsUi,
                          height: WsMetrics.lhUi / WsMetrics.fsUi,
                          fontWeight: WsMetrics.fwMedium,
                          color: ws.text,
                        ),
                      ),
                      Text(hint, style: DangerDialog.text(context)),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
