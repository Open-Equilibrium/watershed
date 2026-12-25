import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'change_steps.dart';

class const VersionName(
  final String when, {
  super.key,
  required final (String, Color) by,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (name, color) = by;
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(text: when),
          TextSpan(
            text: ' · ',
            style: TextStyle(color: context.ws.textMuted),
          ),
          TextSpan(
            children: addressedSpans(context, name),
            style: TextStyle(color: color, fontWeight: WsMetrics.fwSemibold),
          ),
        ],
      ),
      maxLines: 1,
      overflow: .ellipsis,
      style: compactStyle(context.ws.text),
    );
  }
}

class const VersionBar({
  super.key,
  required final bool narrow,
  required final Widget name,
  required final VoidCallback onVersions,
  required final bool on,
  required final String? offReason,
  required final ValueChanged<bool> onShowChanges,
  required final int steps,
  required final ValueNotifier<int> step,
  required final String compared,
  required final String restoring,
  required final VoidCallback? onRestore,
  required final String restoreReason,
}) extends StatelessWidget {
  Widget _showChanges(BuildContext context) {
    final ws = context.ws;
    final enabled = offReason == null;
    final toggle = MergeSemantics(
      child: InkWell(
        onTap: enabled ? () => onShowChanges(!on) : null,
        borderRadius: .circular(WsMetrics.radius),
        child: Row(
          mainAxisSize: .min,
          children: [
            Checkbox(
              key: const Key('show changes'),
              value: on && enabled,
              onChanged: enabled ? (on) => onShowChanges(on ?? false) : null,
            ),
            Text(
              'Show changes',
              style: compactStyle(enabled ? ws.text : ws.textDisabled),
            ),
          ],
        ),
      ),
    );
    return switch (offReason) {
      final reason? => Tooltip(message: reason, child: toggle),
      null => toggle,
    };
  }

  Widget _steps() => ValueListenableBuilder(
    valueListenable: step,
    builder: (context, at, _) => DefaultTextStyle.merge(
      style: compactStyle(context.ws.textMuted),
      child: ChangeSteps(
        at: at + 1,
        count: steps,
        onStep: (by) => step.value = (at + by) % steps,
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final restore = PrimaryButton(
      label: narrow ? 'Restore' : 'Restore version',
      onPressed: onRestore,
      disabledReason: restoreReason,
    );
    final shown = [
      _showChanges(context),
      if (narrow) const Spacer(),
      if (steps > 0) _steps(),
    ];
    return Container(
      padding: const .symmetric(
        horizontal: WsMetrics.space5,
        vertical: WsMetrics.space2,
      ),
      decoration: ruledBox(ws, ws.subtle),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space1,
        children: [
          Row(
            spacing: WsMetrics.space5,
            children: [
              Expanded(
                child: narrow
                    ? InkWell(
                        key: const Key('open versions'),
                        onTap: onVersions,
                        borderRadius: .circular(WsMetrics.radius),
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(minHeight: 36),
                          child: Row(
                            spacing: WsMetrics.space2,
                            children: [
                              Flexible(child: name),
                              Icon(
                                LucideIcons.chevronDown,
                                size: WsMetrics.iconMd,
                                color: ws.textMuted,
                              ),
                            ],
                          ),
                        ),
                      )
                    : name,
              ),
              if (!narrow) ...shown,
              restore,
            ],
          ),
          if (narrow) Row(children: shown),
          Wrap(
            alignment: .spaceBetween,
            spacing: WsMetrics.space5,
            children: [
              Text(compared, style: smallStyle(ws.textMuted)),
              if (restoring.isNotEmpty)
                Text(restoring, style: smallStyle(ws.textMuted)),
            ],
          ),
        ],
      ),
    );
  }
}
