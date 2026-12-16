import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../session/assistant_citation.dart';

Future<String?> askCitationComment(BuildContext context, String? comment) =>
    showDialog<String>(
      context: context,
      builder: (_) => _CitationCommentDialog(initial: comment ?? ''),
    );

class _CitationCommentDialog extends StatefulWidget {
  const _CitationCommentDialog({required this.initial});

  final String initial;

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
                    : () => Navigator.of(context).pop(_text.text),
              ),
            ],
            children: [
              TextField(
                key: const Key('citation-comment'),
                controller: _text,
                autofocus: true,
                minLines: 2,
                maxLines: 6,
                inputFormatters: [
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
            ],
          );
        },
      );

  static const _tooLongReason = 'Comments are limited to 8,000 characters.';
}
