import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'history_dialog.dart' show actorName, agentName, dayOf;
import 'page_views.dart';

class PageEdited extends StatefulWidget {
  const PageEdited({super.key, required this.views, required this.agents});

  final PageViews views;
  final List<HostAgent> agents;

  @override
  State<PageEdited> createState() => _PageEditedState();
}

class _PageEditedState extends State<PageEdited> {
  BridgeEntry? _last;
  int _reads = 0;
  StreamSubscription<String>? _settled;

  @override
  void initState() {
    super.initState();
    widget.views.state.reviews.addListener(_changed);
    _settled = widget.views.settled.listen((_) => _changed());
    _changed();
  }

  @override
  void dispose() {
    widget.views.state.reviews.removeListener(_changed);
    unawaited(_settled?.cancel());
    super.dispose();
  }

  void _changed() => unawaited(_read());

  Future<void> _read() async {
    final read = ++_reads;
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
      if (!mounted || read != _reads) return;
      setState(() => _last = found.entries.firstOrNull);
    } on Object catch (error) {
      if (mounted) state.readFailed(error);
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
