import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'pull_request_lookup.dart';

Future<void> showLinkPullRequestDialog(
  BuildContext context,
  SessionState state,
  HostThread listed,
  GitBackend git,
) async {
  const hint = 'Paste a pull request URL or enter 123 / #123.';
  final lookup = PullRequestLookup(git, singular: 'pull request');
  String? url() => switch (lookup.reference) {
    final reference? when reference.startsWith('https://') => reference,
    _ => lookup.found?.url,
  };
  String failed(Object error) => 'Could not link the pull request. $error';
  await askForm<void>(
    context,
    FormDialog(
      title: 'Link pull request',
      action: 'Link',
      doing: 'Linking…',
      wait: 'Wait until the pull request is linked',
      fields: [lookup],
      missing: () => url() != null
          ? null
          : lookup.resolving
          ? 'Wait until the pull request is found'
          : hint,
      send: () async {
        final HostThread(:host, :root, :thread) = listed;
        await host.linkPullRequest(root, thread.id, url()!);
        unawaited(state.loadThreadsOf(listed.address));
      },
      failed: failed,
      unseen: (error) => state.notify(.error, failed(error)),
      children: (context, form) => [
        Text(hint, style: DangerDialog.text(context)),
        PullRequestLookupField(
          lookup: lookup,
          hint: 'Pull request URL or #42',
          enabled: !form.waiting,
          onSubmitted: form.submit,
          error: !lookup.dirty
              ? null
              : lookup.empty
              ? hint
              : lookup.reference == null
              ? 'Use a pull request URL, 123, or #123.'
              : null,
        ),
      ],
    ),
  );
}
