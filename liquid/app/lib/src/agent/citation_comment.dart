import 'package:flutter/material.dart';

import '../dialog_form.dart';
import '../owned_subtree.dart';
import '../session/assistant_citation.dart';

Future<String?> askCitationComment(BuildContext context, String? comment) =>
    showOwnedDialog<String>(
      context: context,
      builder: (_) => TextDialog(
        title: 'Citation comment',
        action: 'Save',
        label: 'Comment (optional)',
        before: comment ?? '',
        problem: (typed) =>
            typed.trim().length > assistantCitationMaxCommentLength
            ? 'Comments are limited to 8,000 characters.'
            : null,
        lines: 4,
      ),
    );
