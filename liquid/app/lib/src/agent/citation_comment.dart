import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../session/assistant_citation.dart';
import 'key_pastes.dart';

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

class _CitationCommentDialog extends StatefulWidget {
  const _CitationCommentDialog({required this.initial, required this.onSave});

  final String initial;
  final ValueChanged<String> onSave;

  @override
  State<_CitationCommentDialog> createState() => _CitationCommentDialogState();
}

class _CitationCommentDialogState extends State<_CitationCommentDialog> {
  late final _text = TextEditingController(text: widget.initial);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder<TextEditingValue>(
        valueListenable: _text,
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
                        widget.onSave(_text.text);
                        Navigator.of(context).pop();
                      },
              ),
            ],
            children: [
              WithoutKeys(
                builder: (keys) => TextField(
                  key: const Key('citation-comment'),
                  controller: _text,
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
