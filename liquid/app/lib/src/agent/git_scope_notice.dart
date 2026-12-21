import 'package:flutter/material.dart';

import '../session/session_state.dart';
import 'page_notice.dart';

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
  Widget build(BuildContext context) =>
      TitledNotice(title: title, detail: detail);
}
