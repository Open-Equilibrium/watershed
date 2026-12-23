import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../shortcuts/keymap.dart';

Future<Profile?> askProfile(BuildContext context) => showDialog<Profile>(
  context: context,
  barrierDismissible: false,
  builder: (context) => const _FirstStart(),
);

class const _FirstStart() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    void choose(Profile profile) => Navigator.of(context).pop(profile);
    return CallbackShortcuts(
      bindings: {escapeKey: () => choose(.standard)},
      child: Focus(
        autofocus: true,
        child: Dialog(
          backgroundColor: ws.card,
          shape: RoundedRectangleBorder(
            borderRadius: .circular(WsMetrics.radius),
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 620),
            child: Padding(
              padding: const .all(WsMetrics.space6),
              child: Column(
                mainAxisSize: .min,
                crossAxisAlignment: .stretch,
                children: [
                  Text(
                    'How do you want to use the keyboard?',
                    style: Theme.of(context).textTheme.titleSmall
                        ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                  ),
                  const SizedBox(height: WsMetrics.space2),
                  Text(
                    'Pick one. You can switch at any time in Settings → Shortcuts.',
                    style: TextStyle(color: ws.textMuted),
                  ),
                  const SizedBox(height: WsMetrics.space5),
                  IntrinsicHeight(
                    child: Row(
                      crossAxisAlignment: .stretch,
                      children: [
                        Expanded(
                          child: _Choice(
                            cap: '⇪',
                            name: Profile.liquidKey.label,
                            points: const [
                              'Tap Caps Lock in any app to open Liquid.',
                              'In Liquid, hold it to see shortcuts; add a key to run one, like '
                                  'Caps Lock + N for a new thread.',
                              'Shift + Caps Lock still turns capitals on or off.',
                              '⌘ shortcuts keep working.',
                            ],
                            note:
                                'Adds a small background item, so the key also opens Liquid when '
                                'it isn’t running. macOS lists it under Login Items.',
                            action: 'Use ${Profile.liquidKey.label}',
                            onChoose: () => choose(.liquidKey),
                          ),
                        ),
                        const SizedBox(width: WsMetrics.space4),
                        Expanded(
                          child: _Choice(
                            cap: '⌘',
                            name: Profile.standard.label,
                            points: const [
                              'Caps Lock stays as it is.',
                              '⌘ shortcuts, like ⌘N for a new thread.',
                              'Hold ⌘ to see shortcuts.',
                            ],
                            action: 'Use Standard',
                            onChoose: () => choose(.standard),
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class const _Choice({
  required final String cap,
  required final String name,
  required final List<String> points,
  required final String action,
  required final VoidCallback onChoose,
  final String? note,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      color: Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: .circular(WsMetrics.radius),
        side: BorderSide(color: ws.borderStrong),
      ),
      child: InkWell(
        onTap: onChoose,
        borderRadius: .circular(WsMetrics.radius),
        child: Padding(
          padding: const .all(WsMetrics.space4),
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              Row(
                children: [
                  Container(
                    width: 26,
                    height: 26,
                    alignment: .center,
                    decoration: roundedBox(ws.subtle, border: ws.borderStrong),
                    child: Text(cap),
                  ),
                  const SizedBox(width: WsMetrics.space3),
                  Text(
                    name,
                    style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
                  ),
                ],
              ),
              const SizedBox(height: WsMetrics.space3),
              for (final point in points)
                Padding(
                  padding: const .only(bottom: WsMetrics.space1),
                  child: Row(
                    crossAxisAlignment: .start,
                    children: [
                      const Text('•  '),
                      Expanded(child: Text(point)),
                    ],
                  ),
                ),
              if (note case final note?) ...[
                const SizedBox(height: WsMetrics.space2),
                Text(note, style: smallStyle(ws.textFaint)),
              ],
              const Spacer(),
              const SizedBox(height: WsMetrics.space4),
              SecondaryButton(label: action, onPressed: onChoose),
            ],
          ),
        ),
      ),
    );
  }
}
