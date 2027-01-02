import 'package:flutter/widgets.dart';

import '../controls.dart';
import '../theme/tokens.g.dart';
import 'workspace_state.dart';

Widget readWarning(WorkspaceState state) => ValueListenableBuilder(
  valueListenable: state.problem,
  builder: (context, problem, _) => problem == null
      ? const SizedBox.shrink()
      : Padding(
          padding: const .symmetric(horizontal: WsMetrics.space7),
          child: switch (state.retryRead) {
            final retry? => retryNotice(problem, retry),
            null => WarningNotice(problem, danger: true),
          },
        ),
);
