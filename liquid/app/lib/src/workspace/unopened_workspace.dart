import 'package:flutter/material.dart';

import '../controls.dart';
import '../reveal_file.dart';
import '../rust/api/replica.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'confirm_danger.dart';

class const UnopenedWorkspace({
  super.key,
  required final BridgeUnopened unopened,
  final String? problem,
  required final VoidCallback onTryAgain,
  required final VoidCallback onChoose,
  required final VoidCallback onStartNew,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final missing = unopened.why == .missing;
    final body = compactStyle(ws.textMuted);
    return Center(
      child: SingleChildScrollView(
        padding: const .all(WsMetrics.space7),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 460),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space3,
            children: [
              const WarningNotice('This Workspace did not open'),
              SelectableText(switch (unopened.why) {
                .missing =>
                  'Its file is missing, so Liquid did not open a new Workspace '
                      'in its place. Liquid last found it here:',
                .newer =>
                  'It was last saved by a newer Liquid. Update Liquid to open '
                      'it.',
                .older =>
                  'It comes from an older version of Liquid, which this one '
                      'cannot open. Start a new, empty Workspace; this one '
                      'stays as it is.',
                .held =>
                  'It is open in another Liquid. Close it there, then try '
                      'again.',
                .noKey =>
                  'Liquid did not find its key in the $keyStoreName. If the '
                      'key was removed, put it back, then try again. A Workspace '
                      'from an older version of Liquid cannot be opened; '
                      'choose New Workspace in the sidebar to start a new one.',
                .wrongKey =>
                  'The key in the $keyStoreName does not open its file, or the '
                      'file is damaged. The file is here:',
                .other => unopened.text,
              }, style: compactStyle(ws.text)),
              if (missing || unopened.why == .wrongKey)
                SelectableText(
                  unopened.text,
                  style: monoStyle(context, color: ws.textMuted),
                ),
              if (unopened.why == .wrongKey)
                Text(
                  'If the key is wrong, put the right one back, then try '
                  'again. If the file is damaged, move it to another folder, '
                  'together with the files beside it that begin with the same '
                  'name, and keep them all. Then try again and choose a good '
                  'copy.',
                  style: body,
                ),
              if (missing)
                Text(
                  'If the file was moved, choose it. Starting a new, empty '
                  'Workspace keeps this file and its key as they are, in case '
                  'the file comes back.',
                  style: body,
                ),
              if (unopened.untouched)
                Text(
                  'Liquid deleted nothing from this Workspace.',
                  style: body,
                ),
              if (problem case final problem?)
                WarningNotice(problem, danger: true),
              if (unopened.why != .newer)
                Padding(
                  padding: const .only(top: WsMetrics.space2),
                  child: Wrap(
                    spacing: WsMetrics.space2,
                    runSpacing: WsMetrics.space2,
                    children: [
                      if (missing)
                        PrimaryButton(
                          label: 'Choose the file…',
                          onPressed: onChoose,
                        )
                      else if (unopened.why == .older)
                        PrimaryButton(
                          label: 'Start a new, empty Workspace',
                          onPressed: onStartNew,
                        )
                      else
                        PrimaryButton(
                          label: 'Try again',
                          onPressed: onTryAgain,
                        ),
                      if (missing) ...[
                        SecondaryButton(
                          label: 'Try again',
                          onPressed: onTryAgain,
                        ),
                        SecondaryButton(
                          label: 'Start a new, empty Workspace',
                          onPressed: () => _confirmStartNew(context),
                        ),
                      ],
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> _confirmStartNew(BuildContext context) async {
    final confirmed = await confirmDanger(
      context,
      title: 'Start a new, empty Workspace?',
      action: 'Start a new, empty Workspace',
      text:
          'The missing file stays as it is, and its key stays in the '
          '$keyStoreName, so the Workspace opens again if the file comes back. '
          'The new Workspace starts empty in its own folder.',
    );
    if (confirmed) onStartNew();
  }
}
