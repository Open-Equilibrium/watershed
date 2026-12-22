import 'package:flutter/material.dart';

import '../browser/server_view.dart';
import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

BoxDecoration floatingBox(WsPalette ws) =>
    roundedBox(ws.card, border: ws.border).copyWith(boxShadow: ws.shadow);

class PageCard extends StatelessWidget {
  const PageCard({
    super.key,
    required this.label,
    required this.text,
    this.body = const [],
    this.actions = const [],
  });

  final String label;
  final String text;
  final List<Widget> body;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      label: label,
      child: Container(
        padding: const EdgeInsets.all(WsMetrics.space3),
        decoration: floatingBox(ws),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            Text(text, style: TextStyle(color: ws.text)),
            ...body,
            if (actions.isNotEmpty)
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
                spacing: WsMetrics.space2,
                children: actions,
              ),
          ],
        ),
      ),
    );
  }
}

class FileChooserCard extends StatelessWidget {
  const FileChooserCard({
    super.key,
    required this.chooser,
    required this.busy,
    required this.onCancel,
    required this.onChoose,
  });

  final ServerFileChooser chooser;
  final bool busy;
  final VoidCallback onCancel;
  final VoidCallback onChoose;

  @override
  Widget build(BuildContext context) {
    const sending = 'The files are on their way.';
    return PageCard(
      label: 'Choose files for the page',
      text: chooser.multiple
          ? 'The page asks for files.'
          : 'The page asks for a file.',
      actions: [
        SecondaryButton(
          label: 'Cancel',
          disabledReason: sending,
          onPressed: busy ? null : onCancel,
        ),
        PrimaryButton(
          label: chooser.multiple ? 'Choose files' : 'Choose file',
          disabledReason: sending,
          onPressed: busy ? null : onChoose,
        ),
      ],
    );
  }
}

class DownloadCard extends StatelessWidget {
  const DownloadCard({
    super.key,
    required this.name,
    required this.saving,
    required this.onSave,
    required this.onClose,
  });

  final String name;
  final bool saving;
  final VoidCallback onSave;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) => PageCard(
    label: 'Browser download',
    text: 'Downloaded $name',
    actions: [
      SecondaryButton(label: 'Dismiss', onPressed: onClose),
      PrimaryButton(
        label: 'Save',
        disabledReason: 'Saving…',
        onPressed: saving ? null : onSave,
      ),
    ],
  );
}
