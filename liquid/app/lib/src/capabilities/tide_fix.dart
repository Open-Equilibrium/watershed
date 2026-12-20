import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../rust/api/capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/history.dart';
import '../workspace/agent_review.dart';
import '../workspace/workspace_state.dart';

typedef AskTide = Future<void> Function(String request);

String fixRequest(
  String code,
  String fileName,
  String text,
  BridgeDiagnostic error,
) =>
    '[$fileName](liquid://code/$code) line ${error.line}: ${error.message}\n\n'
    '```\n$text\n```';

String sentNotice(String fileName) => '$fileName: sent to agent hosts';

class UnkeptCode extends ValueNotifier<List<BridgeCodeReview>> {
  UnkeptCode(this.state) : super(const []) {
    state.reviews.addListener(_changed);
    unawaited(_read());
  }

  final WorkspaceState state;
  int _reads = 0;
  bool _disposed = false;

  void _changed() => unawaited(_read());

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final found = await state.workspace.capabilitiesCodeReviews();
      if (!_disposed && read == _reads) value = found;
    } on Object catch (error) {
      if (!_disposed) state.readFailed(error);
    }
  }

  @override
  void dispose() {
    _disposed = true;
    state.reviews.removeListener(_changed);
    super.dispose();
  }
}

class CodeReview extends PageReview {
  CodeReview(WorkspaceState state, String code) : super(state, code, const []);

  Map<String, int> _lines = const {};

  int? get line => switch (shown) {
    final shown? => _lines[shown.action],
    null => null,
  };

  @override
  bool shows(BridgePending pending) => _lines.containsKey(pending.action);

  @override
  Future<BridgeReviewMarks> readMarks() async {
    final found = await state.workspace.capabilitiesCodeReviews();
    _lines = {
      for (final review in found)
        if (review.code == page) review.action: review.line,
    };
    return BridgeReviewMarks(
      created: null,
      marks: [
        for (final action in _lines.keys)
          BridgeReviewMark(
            kind: BridgeReviewMarkKind.block,
            action: action,
            block: page,
          ),
      ],
    );
  }
}

class CodeReviewBar extends StatelessWidget {
  const CodeReviewBar({
    super.key,
    required this.review,
    required this.keepFocus,
    required this.keep,
    required this.revert,
  });

  final CodeReview review;
  final FocusNode keepFocus;
  final Future<void> Function(String action) keep;
  final Future<void> Function(String action) revert;

  @override
  Widget build(BuildContext context) {
    final shown = review.shown;
    if (shown == null) return const SizedBox.shrink();
    final who = review.nameOf(shown.actor);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label:
          'Review $who’s change ${review.current + 1} '
          'of ${review.steps.length}',
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.backspace): () =>
              unawaited(revert(shown.action)),
        },
        child: ReviewBar(
          review: review,
          keepFocus: keepFocus,
          onPage: false,
          keep: keep,
          revert: revert,
        ),
      ),
    );
  }
}
