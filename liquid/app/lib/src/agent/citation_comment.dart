import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';

Future<void> editCitationComment(
  BuildContext context,
  SessionState state,
  AssistantCitation cite,
) async {
  final comment = await showDialog<String>(
    context: context,
    builder: (_) => _CitationCommentDialog(initial: cite.comment ?? ''),
  );
  if (comment == null) return;
  final next = comment.trim();
  state.setCitations([
    for (final kept in state.citations.value)
      if (identical(kept, cite))
        cite.withComment(next.isEmpty ? null : next)
      else
        kept,
  ]);
}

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
  Widget build(BuildContext context) => ActionDialog(
    title: 'Citation comment',
    actions: [
      GhostButton(
        label: 'Cancel',
        onPressed: () => Navigator.of(context).pop(),
      ),
      PrimaryButton(
        label: 'Save',
        onPressed: () => Navigator.of(context).pop(_text.text),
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
          LengthLimitingTextInputFormatter(assistantCitationMaxCommentLength),
        ],
        decoration: const InputDecoration(
          isDense: true,
          hintText: 'Add an optional comment...',
        ),
      ),
    ],
  );
}
