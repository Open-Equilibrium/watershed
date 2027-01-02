import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../reveal_file.dart';
import '../rust/api/replica.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const UnopenedWorkspace({
  super.key,
  required final BridgeUnopened unopened,
  required final String name,
  final String? problem,
  required final VoidCallback onTryAgain,
  required final VoidCallback onChoose,
  required final VoidCallback onStartNew,
  required final VoidCallback onDelete,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final missing = unopened.why == .missing;
    final damaged = unopened.why == .wrongKey;
    final deletable = unopened.why == .older || unopened.why == .deleting;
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
                .deleting =>
                  'Liquid began to delete it and did not finish. Delete it '
                      'again to finish.',
                .held =>
                  'It is open in another Liquid. Close it there, then try '
                      'again.',
                .noKey =>
                  'Liquid did not find its key in the $keyStoreName. If the '
                      'key was removed, put it back, then try again. A Workspace '
                      'from an older version of Liquid cannot be opened; '
                      'choose New Workspace in the sidebar to start a new one.',
                .wrongKey =>
                  'Its file is damaged, or its key in the $keyStoreName is '
                      'wrong. Liquid cannot tell which. The file is here:',
                .older || .other => unopened.text,
              }, style: compactStyle(ws.text)),
              if (unopened.why == .older)
                Text(
                  'This Workspace stays as it is until you delete it.',
                  style: body,
                ),
              if (missing || damaged)
                SelectableText(
                  unopened.text,
                  style: monoStyle(context, color: ws.textMuted),
                ),
              if (damaged)
                Text(
                  'A new, empty Workspace gets its own folder. This one stays '
                  'where it is and in the sidebar.\n\n'
                  'If you have a good copy, move this file and those beside it '
                  'that begin with the same name to another folder, then try again.',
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
                    alignment: damaged ? .end : .start,
                    spacing: WsMetrics.space2,
                    runSpacing: WsMetrics.space2,
                    children: [
                      if (damaged)
                        SecondaryButton(
                          label: 'Try again',
                          onPressed: onTryAgain,
                        ),
                      if (missing)
                        PrimaryButton(
                          label: 'Choose the file…',
                          onPressed: onChoose,
                        )
                      else if (deletable || damaged)
                        PrimaryButton(
                          label: 'Start a new, empty Workspace',
                          onPressed: onStartNew,
                        )
                      else
                        PrimaryButton(
                          label: 'Try again',
                          onPressed: onTryAgain,
                        ),
                      if (deletable)
                        SecondaryButton(
                          label: 'Delete this Workspace',
                          onPressed: () => _confirmDelete(context),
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

  Future<void> _confirmDelete(BuildContext context) async {
    final confirmed = await confirmDanger(
      context,
      title: 'Delete the Workspace “$name”?',
      action: 'Delete Workspace',
      cancelFirst: true,
      text:
          'Its files on this device are deleted, and so is its key in the '
          '$keyStoreName, unless another Workspace may still need the key. '
          'Website sign-ins may remain if ownership is unclear. '
          'A copy kept elsewhere may never open again. This cannot be undone.',
    );
    if (confirmed) onDelete();
  }
}
