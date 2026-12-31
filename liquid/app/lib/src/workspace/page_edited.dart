import 'dart:async';

import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../menu.dart';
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
  BridgeLastEdit? _last;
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
    if (widget.views.state.unsaved.holds(widget.views.page)) return;
    if (_reading) {
      _stale = true;
      return;
    }
    _reading = true;
    final state = widget.views.state;
    try {
      final last = await state.workspace.lastEdit(page: widget.views.page);
      if (mounted) setState(() => _last = last);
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

  final _menu = OverlayPortalController();
  BridgeLastEdit? _first;

  Future<void> _details() async {
    try {
      final first = await widget.views.state.workspace.firstEdit(
        page: widget.views.page,
      );
      if (!mounted) return;
      _first = first;
      _menu.show();
    } on Object catch (error) {
      _failed(error);
    }
  }

  MenuWidget _line(String label, BridgeLastEdit? edit) {
    final by = edit == null
        ? '—'
        : edit.name ?? actorName(widget.views.state, edit.actor, widget.agents);
    return MenuWidget(
      Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space2,
        ),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            Expanded(child: Text(label)),
            if (edit != null) Text(editedWhen(edit.at.toInt())),
            Flexible(child: Text(by, overflow: .ellipsis)),
          ],
        ),
      ),
    );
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
    return AnchoredMenu(
      controller: _menu,
      width: 352,
      height: 120,
      onTapOutside: (_) => _menu.hide(),
      menu: (_) => Menu(
        width: 352,
        entries: [
          _line('Last edited', last),
          _line('Created', _first),
          const MenuDivider(),
          MenuRow(
            label: 'Page history',
            onTap: () {
              _menu.hide();
              state.pageHistory.value = widget.views.page;
            },
          ),
        ],
      ),
      child: Semantics(
        button: true,
        child: InkWell(
          onTap: () => unawaited(_details()),
          child: Text.rich(
            key: const Key('page edited'),
            TextSpan(
              text: 'Edited ${editedWhen(last.at.toInt())} by ',
              children: [
                TextSpan(
                  children: addressedSpans(context, last.name ?? name),
                  style: TextStyle(
                    color: color,
                    fontWeight: WsMetrics.fwSemibold,
                  ),
                ),
              ],
            ),
            maxLines: 1,
            overflow: .ellipsis,
            style: _lineOf(context),
          ),
        ),
      ),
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
