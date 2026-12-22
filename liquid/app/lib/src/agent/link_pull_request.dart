import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'pull_request_lookup.dart';

Future<void> showLinkPullRequestDialog(
  BuildContext context,
  SessionState state,
  HostThread listed,
  GitBackend git,
) => showOwnedDialog<void>(
  context: context,
  builder: (_) => _LinkPullRequest(state: state, listed: listed, git: git),
);

class _LinkPullRequest extends StatefulWidget {
  const _LinkPullRequest({
    required this.state,
    required this.listed,
    required this.git,
  });

  final SessionState state;
  final HostThread listed;
  final GitBackend git;

  @override
  State<_LinkPullRequest> createState() => _LinkPullRequestState();
}

class _LinkPullRequestState extends State<_LinkPullRequest> {
  late final _lookup = PullRequestLookup(widget.git, singular: 'pull request')
    ..addListener(() => _error = null);
  bool _linking = false;
  String? _error;

  @override
  void dispose() {
    _lookup.dispose();
    super.dispose();
  }

  String? get _url {
    final reference = _lookup.reference;
    return reference != null && reference.startsWith('https://')
        ? reference
        : _lookup.found?.url;
  }

  Future<void> _link() async {
    final url = _url;
    if (url == null || _linking) return;
    setState(() {
      _linking = true;
      _error = null;
    });
    final HostThread(:host, :root, :thread) = widget.listed;
    try {
      await host.linkPullRequest(root, thread.id, url);
    } on Object catch (error) {
      if (!mounted) {
        widget.state.notify(
          NoticeLevel.error,
          'Could not link the pull request. $error',
        );
        return;
      }
      setState(() {
        _linking = false;
        _error = 'Could not link the pull request. $error';
      });
      return;
    }
    unawaited(widget.state.loadStart());
    if (mounted) Navigator.of(context).pop();
  }

  @override
  Widget build(BuildContext context) =>
      ListenableBuilder(listenable: _lookup, builder: (_, _) => _dialog());

  Widget _dialog() {
    const hint = 'Paste a pull request URL or enter 123 / #123.';
    final validation = !_lookup.dirty
        ? null
        : _lookup.empty
        ? hint
        : _lookup.reference == null
        ? 'Use a pull request URL, 123, or #123.'
        : null;
    return ActionDialog(
      title: 'Link pull request',
      dismissible: !_linking,
      dismissReason: 'Wait until the pull request is linked',
      actions: [
        PrimaryButton(
          label: _linking ? 'Linking…' : 'Link',
          onPressed: _url == null || _linking ? null : () => unawaited(_link()),
          disabledReason: _linking
              ? 'Wait until the pull request is linked'
              : _lookup.resolving
              ? 'Wait until the pull request is found'
              : hint,
        ),
      ],
      children: [
        Text(hint, style: DangerDialog.text(context)),
        PullRequestLookupField(
          lookup: _lookup,
          hint: 'Pull request URL or #42',
          enabled: !_linking,
          onSubmitted: () => unawaited(_link()),
          error: validation ?? _error,
        ),
      ],
    );
  }
}
