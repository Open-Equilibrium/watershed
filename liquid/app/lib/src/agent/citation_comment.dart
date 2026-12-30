import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../pasted_keys/key_pastes.dart';
import '../session/assistant_citation.dart';
import '../text.dart' show OwnsText;

void askCitationComment(
  BuildContext context,
  String? comment,
  ValueChanged<String> onSave,
) => unawaited(
  showOwnedDialog<void>(
    context: context,
    builder: (_) =>
        _CitationCommentDialog(initial: comment ?? '', onSave: onSave),
  ),
);

class const _CitationCommentDialog({
  required final String initial,
  required final ValueChanged<String> onSave,
}) extends StatefulWidget {
  @override
  State<_CitationCommentDialog> createState() => _CitationCommentDialogState();
}

class _CitationCommentDialogState()
    extends State<_CitationCommentDialog>
    with OwnsText {
  @override
  late final input = TextEditingController(text: widget.initial);

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder<TextEditingValue>(
        valueListenable: input,
        builder: (context, value, _) {
          final tooLong =
              value.text.trim().length > assistantCitationMaxCommentLength;
          return ActionDialog(
            title: 'Citation comment',
            actions: [
              GhostButton(
                label: 'Cancel',
                onPressed: () => Navigator.of(context).pop(),
              ),
              PrimaryButton(
                label: 'Save',
                disabledReason: tooLong ? _tooLongReason : null,
                onPressed: tooLong
                    ? null
                    : () {
                        widget.onSave(input.text);
                        Navigator.of(context).pop();
                      },
              ),
            ],
            children: [
              WithoutKeys(
                builder: (keys) => TextField(
                  key: const Key('citation-comment'),
                  controller: input,
                  autofocus: true,
                  minLines: 2,
                  maxLines: 6,
                  contextMenuBuilder: keys.menu,
                  inputFormatters: [
                    keys,
                    LengthLimitingTextInputFormatter(
                      assistantCitationMaxCommentLength,
                    ),
                  ],
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: 'Add an optional comment...',
                    errorText: tooLong ? _tooLongReason : null,
                  ),
                ),
              ),
            ],
          );
        },
      );

  static const _tooLongReason = 'Comments are limited to 8,000 characters.';
}
