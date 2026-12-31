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
import '../waits.dart';
import 'failures.dart';
import 'pull_request_lookup.dart';
import '../owns.dart';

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

ThreadSession startSession(
  SessionState state,
  StartPlace start, {
  bool fresh = false,
}) {
  state.revealThread?.call();
  return state.newSession(
    start: (address: start.address, root: start.root),
    environment: start.environment,
    fresh: fresh,
  );
}

bool refusedWhileRunning(SessionState state, ThreadSession thread) {
  if (thread.status.value == RunStatus.idle) return false;
  state.notify(.warning, stopFirstNotice);
  return true;
}

bool refusedLocalCheckout(SessionState state, StartPlace start) {
  final host = state.hostOf(start.address, start.environment);
  final active = state.thread;
  if (active.worktree.value == null &&
      startOf(active) == start &&
      refusedWhileRunning(state, active)) {
    return true;
  }
  final running = state.recent.value.any(
    (entry) =>
        identical(entry.host, host) &&
        entry.root == start.root &&
        entry.thread.worktree == null &&
        entry.thread.running,
  );
  if (!running) return false;
  state.notify(
    .warning,
    'Stop the running turn in this repository before switching branches.',
  );
  return true;
}

Future<BridgeGitStatus?> localCheckoutStatus(GitBackend git) async {
  try {
    return await git.status(localOnly: true);
  } on Object {
    return null;
  }
}

Future<void> showCheckoutPullRequestDialog(
  BuildContext context,
  SessionState state,
  BridgeGitStatus? status, {
  String? reference,
  ThreadSession? thread,
  GitBackend? git,
  StartPlace? start,
}) async {
  final shown = thread ?? state.thread;
  final checkout = git ?? shown.git.value.backend;
  final place = start ?? startOf(shown);
  status ??= await localCheckoutStatus(checkout);
  if (!context.mounted || state.thread != shown) return;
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

class const _CheckoutPullRequest({
  required final SessionState state,
  required final ThreadSession thread,
  required final BridgeGitStatus? status,
  required final String? reference,
  required final GitBackend git,
  required final StartPlace start,
}) extends StatefulWidget {
  @override
  State<_CheckoutPullRequest> createState() => _CheckoutPullRequestState();
}

class _CheckoutPullRequestState()
    extends State<_CheckoutPullRequest>
    with Waits<_CheckoutPullRequest>, Owns {
  late final _lookup = own(
    PullRequestLookup(
      widget.git,
      singular: terminologyFor(widget.status).singular,
      reference: widget.reference,
    ),
  );

  var _worktree = false;

  bool get _ready => _lookup.found != null && !waiting;

  Future<void> _checkOut({required bool worktree}) async {
    final reference = _lookup.reference;
    if (reference == null || !_ready) return;
    final state = widget.state;
    if (refusedWhileRunning(state, widget.thread) ||
        !worktree && refusedLocalCheckout(state, widget.start)) {
      if (mounted) Navigator.of(context).pop();
      return;
    }
    final singular = terminologyFor(widget.status).singular;
    final failure = 'Failed to prepare $singular thread';
    _worktree = worktree;
    await waitFor(
      () async {
        if (!worktree) {
          await checkCheckout(widget.git, widget.status);
          if (!mounted ||
              refusedWhileRunning(state, widget.thread) ||
              refusedLocalCheckout(state, widget.start)) {
            return;
          }
        }
        final checked = await widget.git.checkOutPullRequest(
          reference,
          worktree: worktree,
        );
        if (mounted) Navigator.of(context).pop();
        state.draftFor(startSession(state, widget.start, fresh: true), checked);
      },
      failed: (error) => '$failure. $error',
      unseen: (error) => state.failed(failure, error),
    );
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
    final notReady = waiting
        ? 'Wait for the checkout to finish'
        : _lookup.resolving
        ? 'Wait until the ${terms.singular} is found'
        : 'Resolve a ${terms.singular} first';
    return ActionDialog(
      title: 'Checkout ${terms.singular}',
      dismissible: !waiting,
      dismissReason: 'Wait for the checkout to finish',
      actions: [
        PrimaryButton(
          label: waiting && _worktree ? 'Preparing worktree…' : 'Worktree',
          onPressed: _ready ? () => unawaited(_checkOut(worktree: true)) : null,
          disabledReason: notReady,
        ),
        SecondaryButton(
          label: waiting && !_worktree ? 'Preparing local…' : 'Local',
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
          enabled: !waiting,
          onSubmitted: () {
            if (_ready) unawaited(_checkOut(worktree: true));
          },
          error: validation ?? problem,
        ),
      ],
    );
  }
}
