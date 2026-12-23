import 'package:flutter/material.dart';

import '../session/session_state.dart';
import 'page_notice.dart';

class const GitScopeNotice({
  super.key,
  required final String title,
  required final String detail,
}) extends StatelessWidget {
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

  @override
  Widget build(BuildContext context) =>
      TitledNotice(title: title, detail: detail);
}
