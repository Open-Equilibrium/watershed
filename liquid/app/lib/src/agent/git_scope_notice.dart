import 'package:flutter/material.dart';

import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class GitScopeNotice extends StatelessWidget {
  const GitScopeNotice({super.key, required this.title, required this.detail});

  factory GitScopeNotice.unscoped(
    SessionState state, {
    required String title,
    required String detail,
  }) {
    final address = state.viewAddress;
    final problem = state.hostProblems.value[address];
    return problem == null
        ? GitScopeNotice(title: title, detail: detail)
        : GitScopeNotice(
            title: "Can’t reach ${state.hostNameOf(address)}",
            detail: problem,
          );
  }

  final String title;
  final String detail;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            Text(
              title,
              style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
            ),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 360),
              child: Text(
                detail,
                textAlign: TextAlign.center,
                style: TextStyle(color: ws.textMuted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
