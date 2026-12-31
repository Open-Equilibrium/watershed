import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../sign_in_page.dart';
import '../theme/icons.dart';
import '../waits.dart';
import 'agent_ask.dart';
import 'failures.dart';
import 'thread_asks.dart';

class SignInAsk(
  final SessionState state,
  final ThreadSession thread,
  final McpSignIn asked,
  final String id,
) extends StatelessWidget with AskCard, PlainAsk {
  this : super(key: ValueKey('sign-in $id'));

  @override
  AskHead get head => thread.headed(
    state,
    'sign-in $id',
    LucideIcons.plug,
    'Sign in to ${asked.server}',
  );

  @override
  AgentAsk ask(BuildContext context) => AgentAsk(
    box: const [Text('The agent needs this sign-in to use the server.')],
    then:
        'You finish it in your browser. The agent can then use the server '
        'with your account.',
    main: AskAnswer('Sign in', spoken: head.title, (context) {
      _begin(context, state, thread, asked);
      return null;
    }),
  );
}

void _begin(
  BuildContext context,
  SessionState state,
  ThreadSession thread,
  McpSignIn asked,
) => unawaited(
  showDialog<void>(
    context: context,
    builder: (_) =>
        _McpSignInDialog(state: state, thread: thread, asked: asked),
  ),
);

class const McpSignInNotice({
  super.key,
  required final SessionState state,
  required final McpSignIn asked,
  required final String text,
  required final bool warning,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: state.outcomes,
    builder: (context, _) => state.thread.mcpSignedIn(asked)
        ? AskLine('Signed in to ${asked.server}', done: true)
        : WarningNotice(
            text,
            info: !warning,
            actions: [
              SecondaryButton(
                label: 'Sign in',
                focusable: true,
                semanticsLabel: 'Sign in to ${asked.server}',
                onPressed: () => _begin(context, state, state.thread, asked),
              ),
            ],
          ),
  );
}

class const _McpSignInDialog({
  required final SessionState state,
  required final ThreadSession thread,
  required final McpSignIn asked,
}) extends StatefulWidget {
  @override
  State<_McpSignInDialog> createState() => _McpSignInDialogState();
}

class _McpSignInDialogState()
    extends State<_McpSignInDialog>
    with Waits<_McpSignInDialog> {
  final _address = TextEditingController();
  BridgeMcpSignInPage? _page;

  @override
  void initState() {
    super.initState();
    unawaited(_start());
  }

  @override
  void dispose() {
    _address
      ..clear()
      ..dispose();
    super.dispose();
  }

  Future<void> _start() => waitFor(() async {
    final page = await widget.thread.startMcpSignIn(widget.asked);
    if (page.url != null) {
      _page = page;
    } else if (page.signedInMs != null) {
      _signedIn();
    }
  });

  Future<void> _open(String url) async {
    final problem = await openSignInPage(url);
    if (mounted) setState(() => this.problem = problem);
  }

  Future<void> _finish() async {
    final address = _address.text.trim();
    final page = _page;
    if (waiting || address.isEmpty || page == null) return;
    _address.clear();
    final _McpSignInDialog(:state, :asked) = widget;
    final finished = await waitFor(
      () async {
        await widget.thread.finishMcpSignIn(asked, page, address);
        _signedIn();
      },
      unseen: (error) =>
          state.failed('Could not sign in to ${asked.server}', error),
    );
    if (!finished && mounted) setState(() => _page = null);
  }

  void _signedIn() {
    if (!mounted) return;
    widget.state.notify(.info, 'Signed in to ${widget.asked.server}');
    Navigator.of(context).pop();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _address,
    builder: (context, _) {
      final url = _page?.url;
      final failedStart = url == null && !waiting;
      return ActionDialog(
        title: 'Sign in to ${widget.asked.server}',
        actions: [
          failedStart
              ? PrimaryButton(
                  label: 'Try again',
                  onPressed: () => unawaited(_start()),
                )
              : PrimaryButton(
                  label: 'Finish sign-in',
                  onPressed: waiting || _address.text.trim().isEmpty
                      ? null
                      : () => unawaited(_finish()),
                  disabledReason: waiting
                      ? 'Wait until the agent host answers'
                      : 'Paste the address first',
                ),
        ],
        children: [
          Text(
            'Approve access in your browser. It then opens a page that may '
            'not load: copy that page’s address and paste it here.',
            style: DangerDialog.text(context),
          ),
          if (url == null && waiting)
            Text('Starting the sign-in…', style: DangerDialog.text(context)),
          if (url != null) ...[
            SignInPage(
              url: url,
              open: 'Open sign-in page',
              onOpen: () => unawaited(_open(url)),
              copy: () => Clipboard.setData(ClipboardData(text: url)),
              onError: (problem) => setState(() => this.problem = problem),
            ),
            PastedBackField(
              label: 'Address of the page your browser opened',
              controller: _address,
              enabled: !waiting,
            ),
          ],
          if (problem case final problem?) WarningNotice(problem, danger: true),
        ],
      );
    },
  );
}
