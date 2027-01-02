import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'page_views.dart';
import 'stored_name.dart';
import 'pending_values.dart';
import 'workspace_state.dart';

abstract class const PageBlock({
  super.key,
  required final PageViews views,
  required final BridgeView view,
}) extends StatefulWidget;

class BlockWatch(
  PageViews views,
  String block,
  Future<void> Function() read,
  void Function(Object) failed, {
  bool settled = true,
  void Function()? changed,
}) {
  this {
    _changes =
        follow(
          views.state.workspace,
          BridgeResource(kind: .block, page: views.page, block: block),
        ).listen((change) {
          seen.heard(change.seq);
          if (changed != null) {
            changed();
          } else if (!seen.current &&
              (!seen.shown || views.pending(block) == 0)) {
            unawaited(read());
          }
        }, onError: failed);
    _refused = views.refused
        .where((id) => id == block)
        .listen((_) => seen.forget());
    if (settled) {
      _settled = views.settled.where((id) => id == block).listen((_) {
        if (changed != null || !seen.current) unawaited(read());
      });
    }
  }

  late final StreamSubscription<BridgeChange> _changes;
  late final StreamSubscription<String> _refused;
  StreamSubscription<String>? _settled;
  final seen = SeenChanges();

  void dispose() {
    unawaited(_changes.cancel());
    unawaited(_refused.cancel());
    unawaited(_settled?.cancel());
  }
}

class const ViewTitle({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  final FocusNode? focusNode,
  final bool? selectAllOnFocus,
  final VoidCallback? onSubmitted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => NameField(
    label: 'Title',
    target: views.state.pendingValues.editing(
      draftAt(views.page, view: view.id),
      view,
    ),
    restore: () async {
      final at = views.indexOf(view.id);
      if (at == null) return null;
      final answer = await views.state.read(
        query(.views, page: views.page, start: at, limit: 1),
      );
      final stored = answer.views.single;
      return stored.id == view.id ? (stored.title, answer.revision) : null;
    },
    owner: views.state,
    stored: view.title,
    rename: (version, name) => views.write(
      mutation(
        .renameView,
        page: views.page,
        view: view.id,
        text: name,
        version: version,
      ),
      [view.id],
    ),
    focusNode: focusNode,
    selectAllOnFocus: selectAllOnFocus,
    onSubmitted: onSubmitted,
    style: TextStyle(
      fontSize: WsMetrics.fsProse,
      fontWeight: WsMetrics.fwSemibold,
      color: context.ws.text,
    ),
  );
}
