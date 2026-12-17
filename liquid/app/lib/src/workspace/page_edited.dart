import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/history.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'history_dialog.dart' show actorName, agentName, dayOf;
import 'page_views.dart';

const _settle = Duration(seconds: 1);

class PageEdited extends StatefulWidget {
  const PageEdited({
    super.key,
    required this.views,
    required this.area,
    required this.agents,
  });

  final PageViews views;
  final String area;
  final List<HostAgent> agents;

  @override
  State<PageEdited> createState() => _PageEditedState();
}

class _PageEditedState extends State<PageEdited> {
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
    state.tables.addListener(_changed);
    final page = widget.views.page;
    _subscriptions
      ..add(widget.views.settled.listen((_) => _changed()))
      ..add(
        follow(
          state.workspace,
          BridgeResource(kind: BridgeResourceKind.views, page: page),
        ).listen((_) => _changed()),
      )
      ..add(
        follow(
          state.workspace,
          BridgeResource(kind: BridgeResourceKind.pages, area: widget.area),
        ).listen((change) {
          if (change.resource.page case final renamed? when renamed != page) {
            return;
          }
          _changed();
        }),
      );
    unawaited(_read());
  }

  @override
  void dispose() {
    final state = widget.views.state;
    state.reviews.removeListener(_changed);
    state.tables.removeListener(_changed);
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
      if (mounted) state.readFailed(error);
    } finally {
      _reading = false;
    }
    if (_stale && mounted) {
      _stale = false;
      _changed();
    }
  }

  @override
  Widget build(BuildContext context) {
    final last = _last;
    if (last == null) return const SizedBox.shrink();
    final ws = context.ws;
    final state = widget.views.state;
    final actor = last.actor;
    final (name, color) = switch (actor.kind) {
      BridgeActorKind.person => ('you', ws.person),
      BridgeActorKind.agent => (
        agentName(state, actor, widget.agents),
        actor.id == state.builtInAgent ? ws.tide : ws.text,
      ),
      BridgeActorKind.automation => (
        actorName(state, actor, widget.agents),
        ws.text,
      ),
    };
    return Text.rich(
      key: const Key('page edited'),
      TextSpan(
        text: 'Edited ${_when(last.at.toInt())} by ',
        children: [
          TextSpan(
            text: name,
            style: TextStyle(color: color, fontWeight: WsMetrics.fwSemibold),
          ),
        ],
      ),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: WsMetrics.fsCompact,
        height: WsMetrics.lhCompact / WsMetrics.fsCompact,
        color: ws.textFaint,
      ),
    );
  }
}

String _when(int at) {
  final time = DateTime.fromMillisecondsSinceEpoch(at);
  final day = dayOf(time, DateTime.now());
  final clock = DateFormat.Hm('en_US').format(time);
  return switch (day) {
    'Today' => clock,
    'Yesterday' => 'yesterday $clock',
    _ => day,
  };
}
