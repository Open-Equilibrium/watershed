import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';
import 'pull_request_lookup.dart';

const stopFirstNotice = 'Stop the current turn to switch worktrees.';

typedef StartPlace = ({String? address, String? environment, String? root});

StartPlace startOf(ThreadSession thread) => thread.draft
    ? (
        address: thread.startAddress,
        environment: thread.startEnvironment,
        root: thread.startRoot.value,
      )
    : (
        address: thread.address,
        environment: thread.environment,
        root: thread.root,
      );

void startSession(SessionState state, StartPlace start) {
  state.revealThread?.call();
  state.newSession(
    start: (address: start.address, root: start.root),
    environment: start.environment,
  );
}

bool refusedWhileRunning(SessionState state, ThreadSession thread) {
  if (thread.status.value == RunStatus.idle) return false;
  state.notify(NoticeLevel.warning, stopFirstNotice);
  return true;
}

Future<void> showCheckoutPullRequestDialog(
  BuildContext context,
  SessionState state,
  BridgeGitStatus? status, {
  String? reference,
  ThreadSession? thread,
  GitBackend? git,
  StartPlace? start,
}) {
  final shown = thread ?? state.thread;
  final checkout = git ?? shown.git.value.backend;
  final place = start ?? startOf(shown);
  return showOwnedDialog<void>(
    context: context,
    builder: (_) => _CheckoutPullRequest(
      state: state,
      thread: shown,
      status: status,
      reference: reference,
      git: checkout,
      start: place,
    ),
  );
}

class _CheckoutPullRequest extends StatefulWidget {
  const _CheckoutPullRequest({
    required this.state,
    required this.thread,
    required this.status,
    required this.reference,
    required this.git,
    required this.start,
  });

  final SessionState state;
  final ThreadSession thread;
  final BridgeGitStatus? status;
  final String? reference;
  final GitBackend git;
  final StartPlace start;

  @override
  State<_CheckoutPullRequest> createState() => _CheckoutPullRequestState();
}

class _CheckoutPullRequestState extends State<_CheckoutPullRequest> {
  late final _lookup = PullRequestLookup(
    widget.git,
    singular: terminologyFor(widget.status).singular,
    reference: widget.reference,
  );

  String? _preparing;
  String? _prepareError;

  @override
  void dispose() {
    _lookup.dispose();
    super.dispose();
  }

  bool get _ready => _lookup.found != null && _preparing == null;

  Future<void> _checkOut({required bool worktree}) async {
    final reference = _lookup.reference;
    if (reference == null || !_ready) return;
    final state = widget.state;
    if (refusedWhileRunning(state, widget.thread)) {
      if (mounted) Navigator.of(context).pop();
      return;
    }
    final singular = terminologyFor(widget.status).singular;
    setState(() {
      _preparing = worktree ? 'worktree' : 'local';
      _prepareError = null;
    });
    try {
      final checked = await widget.git.checkOutPullRequest(
        reference,
        worktree: worktree,
      );
      if (mounted) Navigator.of(context).pop();
      startSession(state, widget.start);
      state.draftFor(state.thread, checked);
    } on Object catch (error) {
      final failure = 'Failed to prepare $singular thread';
      if (!mounted) return state.failed(failure, error);
      setState(() {
        _preparing = null;
        _prepareError = '$failure. $error';
      });
    }
  }

  @override
  Widget build(BuildContext context) =>
      ListenableBuilder(listenable: _lookup, builder: (_, _) => _dialog());

  Widget _dialog() {
    final ws = context.ws;
    final terms = terminologyFor(widget.status);
    final provider = widget.status?.provider;
    final validation = !_lookup.dirty
        ? null
        : _lookup.empty
        ? 'Paste a ${terms.singular} URL, checkout command, or enter 123 / #123.'
        : _lookup.reference == null
        ? 'Use a ${terms.singular} URL, checkout command, 123, or #123.'
        : null;
    final notReady = _preparing != null
        ? 'Wait for the checkout to finish'
        : _lookup.resolving
        ? 'Wait until the ${terms.singular} is found'
        : 'Resolve a ${terms.singular} first';
    return ActionDialog(
      title: 'Checkout ${terms.singular}',
      dismissible: _preparing == null,
      dismissReason: 'Wait for the checkout to finish',
      actions: [
        PrimaryButton(
          label: _preparing == 'worktree' ? 'Preparing worktree…' : 'Worktree',
          onPressed: _ready ? () => unawaited(_checkOut(worktree: true)) : null,
          disabledReason: notReady,
        ),
        SecondaryButton(
          label: _preparing == 'local' ? 'Preparing local…' : 'Local',
          onPressed: _ready
              ? () => unawaited(_checkOut(worktree: false))
              : null,
          disabledReason: notReady,
        ),
      ],
      children: [
        Text(
          'Resolve a ${provider == null ? '' : '$provider '}${terms.singular}, '
          'then create the draft thread in the main repo or in a dedicated worktree.',
          style: DangerDialog.text(context),
        ),
        Text(
          capitalized(terms.singular),
          style: compactStyle(ws.text, WsMetrics.fwMedium),
        ),
        PullRequestLookupField(
          lookup: _lookup,
          hint: '${terms.short} URL, checkout command, or #42',
          enabled: _preparing == null,
          onSubmitted: () {
            if (_ready) unawaited(_checkOut(worktree: true));
          },
          error: validation ?? _prepareError,
        ),
      ],
    );
  }
}
