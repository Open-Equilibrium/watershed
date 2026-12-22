import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

final _command = RegExp(r'^gh\s+pr\s+checkout\s+(\S+)$');
final _number = RegExp(r'^#?(\d+)$');

String? pullRequestReference(String input) {
  final text = input.trim();
  final argument = _command.firstMatch(text)?.group(1) ?? text;
  final number = _number.firstMatch(argument)?.group(1);
  if (number != null) return number;
  return argument.startsWith('https://') ? argument : null;
}

class PullRequestLookup extends ChangeNotifier {
  PullRequestLookup(this.git, {required this.singular, String? reference})
    : input = TextEditingController(text: reference) {
    if (reference != null) _look(reference);
  }

  static const _wait = Duration(milliseconds: 450);

  final GitBackend git;
  final String singular;
  final TextEditingController input;

  Timer? _timer;
  int _attempt = 0;
  bool _disposed = false;

  bool dirty = false;
  String? reference;
  BridgeResolvedPullRequest? found;
  bool resolving = false;
  String? error;

  bool get empty => input.text.trim().isEmpty;

  void changed(String text) {
    dirty = true;
    _look(text);
  }

  void _look(String text) {
    final attempt = ++_attempt;
    _timer?.cancel();
    found = null;
    error = null;
    final wanted = reference = pullRequestReference(text);
    resolving = wanted != null;
    if (wanted != null) {
      _timer = Timer(_wait, () => unawaited(_resolve(wanted, attempt)));
    }
    notifyListeners();
  }

  Future<void> _resolve(String wanted, int attempt) async {
    BridgeResolvedPullRequest? read;
    String? failure;
    try {
      read = await git.resolvePullRequest(wanted);
    } on Object catch (error) {
      failure = 'Could not resolve the $singular. $error';
    }
    if (_disposed || attempt != _attempt) return;
    found = read;
    error = failure;
    resolving = false;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    input.dispose();
    super.dispose();
  }
}

class PullRequestLookupField extends StatelessWidget {
  const PullRequestLookupField({
    super.key,
    required this.lookup,
    required this.hint,
    required this.enabled,
    required this.onSubmitted,
    this.error,
  });

  final PullRequestLookup lookup;
  final String hint;
  final bool enabled;
  final VoidCallback onSubmitted;
  final String? error;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space3,
    children: [
      TextField(
        controller: lookup.input,
        autofocus: true,
        readOnly: !enabled,
        onChanged: lookup.changed,
        onSubmitted: (_) => onSubmitted(),
        decoration: InputDecoration(isDense: true, hintText: hint),
      ),
      if (lookup.found case final pr?) _Found(pr: pr),
      if (lookup.resolving)
        Row(
          spacing: WsMetrics.space3,
          children: [
            const SizedBox.square(
              dimension: 14,
              child: CircularProgressIndicator(strokeWidth: 1.5),
            ),
            Text(
              'Resolving ${lookup.singular}…',
              style: DangerDialog.text(context),
            ),
          ],
        ),
      if (error ?? lookup.error case final error?)
        WarningNotice(error, danger: true),
    ],
  );
}

class _Found extends StatelessWidget {
  const _Found({required this.pr});

  final BridgeResolvedPullRequest pr;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  pr.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: compactStyle(ws.text, WsMetrics.fwMedium),
                ),
                Text(
                  '#${pr.number} · ${pr.head} to ${pr.base}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: smallStyle(ws.textMuted),
                ),
              ],
            ),
          ),
          const SizedBox(width: WsMetrics.space3),
          Text(
            capitalized(pr.state),
            style: compactStyle(pr.state == 'open' ? ws.success : ws.textMuted),
          ),
        ],
      ),
    );
  }
}
