import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class MissingWorkspace extends StatelessWidget {
  const MissingWorkspace({
    super.key,
    required this.path,
    required this.onChoose,
    required this.onStartNew,
  });

  final String path;

  final VoidCallback onChoose;

  final VoidCallback onStartNew;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(WsMetrics.space7),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 460),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: WsMetrics.space3,
            children: [
              const WarningNotice(
                'This Workspace’s file is missing, so Liquid did not open a new '
                'Workspace in its place. Liquid last found it here:',
              ),
              SelectableText(
                path,
                style: monoStyle(context, color: ws.textMuted),
              ),
              Text(
                'If the file was moved, choose it. Starting a new, empty '
                'Workspace keeps this file and its key as they are, in case '
                'the file comes back.',
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  color: ws.textMuted,
                ),
              ),
              Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                children: [
                  PrimaryButton(label: 'Choose the file…', onPressed: onChoose),
                  SecondaryButton(
                    label: 'Start a new, empty Workspace',
                    onPressed: () => _confirmStartNew(context),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> _confirmStartNew(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => DangerDialog(
        title: 'Start a new, empty Workspace?',
        action: 'Start a new, empty Workspace',
        children: [
          Text(
            'The missing file stays as it is, and its key stays in the '
            'keychain, so the Workspace opens again if the file comes back. '
            'The new Workspace starts empty in its own folder.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed == true) onStartNew();
  }
}
