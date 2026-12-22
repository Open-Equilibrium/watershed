import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../sign_in_page.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class McpSignInNotice extends StatelessWidget {
  const McpSignInNotice({
    super.key,
    required this.state,
    required this.asked,
    required this.text,
    required this.warning,
  });

  final SessionState state;
  final BridgeMcpSignIn asked;
  final String text;
  final bool warning;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: state.mcpSignedIn,
    builder: (context, _) => state.thread.mcpSignedIn(asked)
        ? _signedIn(context)
        : asked.requested
        ? _card(context)
        : WarningNotice(
            text,
            info: !warning,
            actions: [
              SecondaryButton(
                label: 'Sign in',
                focusable: true,
                semanticsLabel: 'Sign in to ${asked.server}',
                onPressed: () => _begin(context),
              ),
            ],
          ),
  );

  void _begin(BuildContext context) => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) =>
          _McpSignInDialog(state: state, thread: state.thread, asked: asked),
    ),
  );

  Widget _card(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(ws.card, border: ws.border),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(LucideIcons.plug, size: WsMetrics.iconSm, color: ws.textMuted),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Sign in to ${asked.server}',
                  style: uiStyle(ws.text, WsMetrics.fwMedium),
                ),
                Text(
                  'The agent needs this sign-in to use the server. You’ll '
                  'finish it in your browser.',
                  style: smallStyle(ws.textMuted),
                ),
              ],
            ),
          ),
          PrimaryButton(
            label: 'Sign in',
            focusable: true,
            semanticsLabel: 'Sign in to ${asked.server}',
            onPressed: () => _begin(context),
          ),
        ],
      ),
    );
  }

  Widget _signedIn(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      liveRegion: true,
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(LucideIcons.check, size: WsMetrics.iconSm, color: ws.success),
          Expanded(
            child: Text(
              'Signed in to ${asked.server}',
              style: compactStyle(ws.textMuted),
            ),
          ),
        ],
      ),
    );
  }
}

class _McpSignInDialog extends StatefulWidget {
  const _McpSignInDialog({
    required this.state,
    required this.thread,
    required this.asked,
  });

  final SessionState state;
  final ThreadSession thread;
  final BridgeMcpSignIn asked;

  @override
  State<_McpSignInDialog> createState() => _McpSignInDialogState();
}

class _McpSignInDialogState extends State<_McpSignInDialog> {
  final _address = TextEditingController();
  BridgeMcpSignInPage? _page;
  String? _problem;
  var _asking = false;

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

  Future<void> _start() => _ask(() async {
    final page = await widget.thread.startMcpSignIn(widget.asked);
    if (page.url != null) {
      _page = page;
      return false;
    }
    if (page.signedInMs == null) throw 'T3 did not confirm the sign-in.';
    return true;
  });

  Future<void> _open(String url) async {
    final problem = await openSignInPage(url);
    if (mounted) setState(() => _problem = problem);
  }

  Future<void> _finish() async {
    final address = _address.text.trim();
    final page = _page;
    if (_asking || address.isEmpty || page == null) return;
    _address.clear();
    await _ask(() async {
      await widget.thread.finishMcpSignIn(widget.asked, page, address);
      return true;
    });
  }

  Future<void> _ask(Future<bool> Function() step) async {
    setState(() {
      _asking = true;
      _problem = null;
    });
    var done = false;
    String? problem;
    try {
      done = await step();
    } on Object catch (error) {
      problem = '$error';
    }
    if (!mounted) return;
    if (done) {
      widget.state.notify(
        NoticeLevel.info,
        'Signed in to ${widget.asked.server}',
      );
      Navigator.of(context).pop();
      return;
    }
    setState(() {
      _asking = false;
      _problem = problem;
    });
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _address,
    builder: (context, _) {
      final url = _page?.url;
      final failedStart = url == null && !_asking;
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
                  onPressed: _asking || _address.text.trim().isEmpty
                      ? null
                      : () => unawaited(_finish()),
                  disabledReason: _asking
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
          if (url == null && _asking)
            Text('Starting the sign-in…', style: DangerDialog.text(context)),
          if (url != null) ...[
            SignInPage(
              url: url,
              open: 'Open sign-in page',
              onOpen: () => unawaited(_open(url)),
              copy: () => Clipboard.setData(ClipboardData(text: url)),
              onError: (problem) => setState(() => _problem = problem),
            ),
            PastedBackField(
              label: 'Address of the page your browser opened',
              controller: _address,
              enabled: !_asking,
            ),
          ],
          if (_problem case final problem?)
            WarningNotice(problem, danger: true),
        ],
      );
    },
  );
}
