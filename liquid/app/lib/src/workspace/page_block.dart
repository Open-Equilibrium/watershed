import 'dart:async';

import 'package:flutter/widgets.dart';

import '../rust/api/workspace.dart';
import 'follow.dart';
import 'page_views.dart';
import 'stored_name.dart';
import 'workspace_state.dart';

abstract class PageBlock extends StatefulWidget {
  const PageBlock({super.key, required this.views, required this.view});

  final PageViews views;
  final BridgeView view;
}

class BlockWatch {
  BlockWatch(
    PageViews views,
    String block,
    Future<void> Function() read,
    void Function(Object) failed, {
    bool settled = true,
    void Function(BridgeChange change)? changed,
  }) {
    _changes = follow(
      views.state.workspace,
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: views.page,
        block: block,
      ),
    ).listen(changed ?? (_) => unawaited(read()), onError: failed);
    if (settled) {
      _settled = views.settled
          .where((id) => id == block)
          .listen((_) => unawaited(read()));
    }
  }

  late final StreamSubscription<BridgeChange> _changes;
  StreamSubscription<String>? _settled;

  void dispose() {
    unawaited(_changes.cancel());
    unawaited(_settled?.cancel());
  }
}

abstract class NamedBlockState<T extends PageBlock> extends State<T>
    with NamedState<T> {
  NamedBlockState(this.nameLabel);

  @override
  final String nameLabel;

  @override
  WorkspaceState get nameOwner => widget.views.state;

  @override
  String get storedName => widget.view.title;

  @override
  Future<void> rename(String name) => widget.views.write(
    mutation(
      BridgeMutationKind.renameView,
      page: widget.views.page,
      view: widget.view.id,
      text: name,
    ),
    [widget.view.id],
  );

  @override
  void didUpdateWidget(T oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.view.title != oldWidget.view.title &&
        widget.views.pending(widget.view.id) == 0) {
      showName();
    }
  }
}
