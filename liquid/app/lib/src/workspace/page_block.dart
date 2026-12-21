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
  }) {
    _changes = follow(
      views.state.workspace,
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: views.page,
        block: block,
      ),
    ).listen((_) => unawaited(read()), onError: failed);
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

abstract class NamedBlockState<T extends PageBlock> extends State<T> {
  NamedBlockState(String label) : nameFocus = FocusNode(debugLabel: label);

  final FocusNode nameFocus;
  late final name = StoredName(
    widget.view.title,
    rename: (title) => widget.views.write(
      mutation(
        BridgeMutationKind.renameView,
        page: widget.views.page,
        view: widget.view.id,
        text: title,
      ),
      [widget.view.id],
    ),
    restore: () async => mounted ? widget.view.title : null,
    quitting: () => widget.views.state.quitting,
    replaced: () {
      if (mounted) setState(() {});
    },
  );

  @override
  void initState() {
    super.initState();
    widget.views.state.finishing.add(name.typed);
    nameFocus.addListener(() {
      if (!nameFocus.hasFocus) finishName();
    });
  }

  void finishName() => name.write();

  @override
  void didUpdateWidget(T oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.view.title != oldWidget.view.title &&
        !nameFocus.hasFocus &&
        widget.views.pending(widget.view.id) == 0) {
      name.show(widget.view.title);
    }
  }

  @override
  void dispose() {
    widget.views.state.finishing.remove(name.typed);
    name.dispose();
    nameFocus.dispose();
    super.dispose();
  }
}
