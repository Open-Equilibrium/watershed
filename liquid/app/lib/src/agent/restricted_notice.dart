import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'approval_card.dart';

class const RestrictedNotice({super.key, required final SessionState state})
    extends StatefulWidget {
  @override
  State<RestrictedNotice> createState() => _RestrictedNoticeState();
}

class _RestrictedNoticeState() extends State<RestrictedNotice> {
  late final _window = AppLifecycleListener(
    onResume: () => unawaited(widget.state.thread.readAccess()),
  );
  bool _stopping = false;

  @override
  void initState() {
    super.initState();
    _window;
  }

  @override
  void dispose() {
    _window.dispose();
    super.dispose();
  }

  Future<void> _stop() async {
    setState(() => _stopping = true);
    await widget.state.thread.stop();
    if (mounted) setState(() => _stopping = false);
  }

  @override
  Widget build(BuildContext context) {
    final thread = widget.state.thread;
    return ListenableBuilder(
      listenable: .merge([thread.request, thread.status]),
      builder: (context, _) => SingleChildScrollView(
        child: Column(
          crossAxisAlignment: .start,
          spacing: WsMetrics.space2,
          children: [
            if (thread.request.value case final request?)
              if (request.approval case final approval?)
                ApprovalRow(
                  key: ValueKey(request.id),
                  state: widget.state,
                  thread: thread,
                  request: request,
                  approval: approval,
                ),
            Row(
              children: [
                Expanded(
                  child: Text(
                    'This thread can’t continue in Liquid',
                    style: TextStyle(
                      color: context.ws.warning,
                      fontWeight: WsMetrics.fwSemibold,
                    ),
                  ),
                ),
                if (thread.status.value != .idle)
                  StopButton(
                    onPressed: _stopping ? null : () => unawaited(_stop()),
                  ),
              ],
            ),
            const Text(
              'This thread started with restricted access. Continuing would '
              'require Full Access. Liquid left its restrictions in place and '
              'sent no message. To continue, the host operator changes it in '
              'T3 Code. Then return to this window or open the thread again.',
            ),
          ],
        ),
      ),
    );
  }
}
