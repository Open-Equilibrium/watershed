import 'dart:async';

import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../rust/api/history.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'history_dialog.dart' show actorName, agentName, dayOf;
import 'page_views.dart';
import '../format.dart';

const _settle = Duration(seconds: 1);

TextStyle _lineOf(BuildContext context) => TextStyle(
  fontSize: WsMetrics.fsCompact,
  height: WsMetrics.lhCompact / WsMetrics.fsCompact,
  color: context.ws.textFaint,
);

class const PageNotEdited({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Text('', style: _lineOf(context));
}

class const PageEdited({
  super.key,
  required final PageViews views,
  required final String area,
  final String? table,
  required final List<HostAgent> agents,
}) extends StatefulWidget {
  @override
  State<PageEdited> createState() => _PageEditedState();
}

class _PageEditedState() extends State<PageEdited> {
  BridgeEntry? _last;
  Timer? _timer;
  bool _reading = false;
  bool _stale = false;
  final _subscriptions = <StreamSubscription<Object?>>[];

  @override
  void initState() {
    super.initState();
    final state = widget.views.state;
    state.reviews.addListener(_changed);
    widget.views.addListener(_changed);
    final page = widget.views.page;
    _subscriptions
      ..add(widget.views.written.listen((_) => _changed()))
      ..add(
        follow(
          state.workspace,
          BridgeResource(kind: .pages, area: widget.area),
        ).skip(1).listen((change) {
          if (change.resource.page case final changedPage?
              when changedPage != page) {
            return;
          }
          _changed();
        }, onError: _failed),
      );
    if (widget.table case final table?) {
      _subscriptions.add(
        follow(
          state.workspace,
          BridgeResource(kind: .table, block: table),
        ).skip(1).listen((_) => _changed(), onError: _failed),
      );
    }
    unawaited(_read());
  }

  @override
  void dispose() {
    widget.views.state.reviews.removeListener(_changed);
    widget.views.removeListener(_changed);
    for (final subscription in _subscriptions) {
      unawaited(subscription.cancel());
    }
    _timer?.cancel();
    super.dispose();
  }

  void _changed() {
    _timer?.cancel();
    _timer = Timer(_settle, _read);
  }

  Future<void> _read() async {
    _timer = null;
    if (_reading) {
      _stale = true;
      return;
    }
    _reading = true;
    final state = widget.views.state;
    try {
      final found = await state.workspace.history(
        asked: BridgeEntryQuery(
          page: widget.views.page,
          agents: false,
          toReview: false,
          limit: 1,
        ),
      );
      if (mounted) setState(() => _last = found.entries.firstOrNull);
    } on Object catch (error) {
      _failed(error);
    } finally {
      _reading = false;
    }
    if (_stale && mounted) {
      _stale = false;
      _changed();
    }
  }

  void _failed(Object error) {
    if (mounted) widget.views.state.readFailed(error);
  }

  @override
  Widget build(BuildContext context) {
    final last = _last;
    if (last == null) return const PageNotEdited();
    final ws = context.ws;
    final state = widget.views.state;
    final actor = last.actor;
    final (name, color) = switch (actor.kind) {
      .person => ('you', ws.person),
      .agent => (
        agentName(state, actor, widget.agents),
        actor.id == state.builtInAgent ? ws.tide : ws.text,
      ),
      .automation => (actorName(state, actor, widget.agents), ws.text),
    };
    return Text.rich(
      key: const Key('page edited'),
      TextSpan(
        text: 'Edited ${editedWhen(last.at.toInt())} by ',
        children: [
          TextSpan(
            children: addressedSpans(context, name),
            style: TextStyle(color: color, fontWeight: WsMetrics.fwSemibold),
          ),
        ],
      ),
      maxLines: 1,
      overflow: .ellipsis,
      style: _lineOf(context),
    );
  }
}

String editedWhen(int at) {
  final time = DateTime.fromMillisecondsSinceEpoch(at);
  final day = dayOf(time, .now());
  final clock = formatClock(time);
  return switch (day) {
    'Today' => clock,
    'Yesterday' => 'yesterday $clock',
    _ => day,
  };
}
