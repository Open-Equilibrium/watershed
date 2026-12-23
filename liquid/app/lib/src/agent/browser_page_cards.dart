import 'package:flutter/material.dart';

import '../browser/server_view.dart';
import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

BoxDecoration floatingBox(WsPalette ws) =>
    roundedBox(ws.card, border: ws.border).copyWith(boxShadow: ws.shadow);

class const PageCard({
  super.key,
  required final String label,
  required final String text,
  final Widget? title,
  final List<Widget> body = const [],
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      label: label,
      child: Container(
        padding: const .all(WsMetrics.space3),
        decoration: floatingBox(ws),
        child: Column(
          crossAxisAlignment: .stretch,
          mainAxisSize: .min,
          spacing: WsMetrics.space2,
          children: [
            ?title,
            if (text.isNotEmpty)
              Flexible(
                child: SingleChildScrollView(
                  child: Text(text, style: TextStyle(color: ws.text)),
                ),
              ),
            ...body,
            if (actions.isNotEmpty)
              Row(
                mainAxisAlignment: .end,
                spacing: WsMetrics.space2,
                children: actions,
              ),
          ],
        ),
      ),
    );
  }
}

class const FileChooserCard({
  super.key,
  required final ServerFileChooser chooser,
  required final bool busy,
  required final VoidCallback onCancel,
  required final VoidCallback onChoose,
}) extends StatelessWidget {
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

class const DownloadCard({
  super.key,
  required final String text,
  final bool saving = false,
  required final VoidCallback onSave,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PageCard(
    label: 'Browser download',
    text: text,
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
