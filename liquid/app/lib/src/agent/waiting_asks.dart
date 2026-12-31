import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_ask.dart';
import 'agent_cards.dart';
import 'routine_request_card.dart';
import 'thread_asks.dart';
import 'thread_word.dart' show waitsOnYou;

class const WaitingAsks({
  super.key,
  required final SessionState state,
  required final AgentCards? cards,
  required final ValueListenable<Set<String>> away,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<WaitingAsks> createState() => _WaitingAsksState();
}

class _WaitingAsksState() extends State<WaitingAsks> {
  bool _open = false;

  ThreadKey? get _here =>
      widget.state.thread.session == null ? null : widget.state.thread.key;

  List<AskCard> _own() {
    final WaitingAsks(:state, :cards) = widget;
    return [
      ...threadAsks(state, state.thread),
      if (_here case final here?) ...?cards?.asksOf(here),
    ];
  }

  List<AskCard> _elsewhere() {
    final WaitingAsks(:state, :cards) = widget;
    double at(AskCard ask) => ask.head.askedMs?.toDouble() ?? .maxFinite;
    return [
      for (final ask in cards?.asks ?? const <AskCard>[])
        if (ask.head.thread != _here) ask,
      for (final listed in state.recent.value)
        if (waitsOnYou(listed.thread) &&
            !listed.thread.archived &&
            !listed.thread.signals.providerSubagent &&
            listed.key != _here)
          _ThreadAsks(state, listed),
    ]..sort((left, right) => at(left).compareTo(at(right)));
  }

  void _go(AskCard ask) {
    final WaitingAsks(:state, :cards) = widget;
    setState(() => _open = false);
    if (cards != null && ask is! _ThreadAsks) {
      return cards.open(ask.head.thread!, request: ask is RoutineAsk);
    }
    state.revealThread?.call();
    unawaited(state.openListed((ask as _ThreadAsks).listed));
  }

  @override
  Widget build(BuildContext context) {
    final WaitingAsks(:state, :cards, :away, :child) = widget;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [
        ListenableBuilder(
          listenable: .merge([
            threadAsksOf(state, state.thread),
            away,
            ?cards?.changes,
          ]),
          builder: (context, _) => _strip(),
        ),
        Flexible(child: child),
      ],
    );
  }

  Widget _strip() {
    final ws = context.ws;
    final own = _own();
    final asks = [
      for (final ask in own)
        if (widget.away.value.contains(ask.head.id)) ask,
      if (widget.state.main == null) ..._elsewhere(),
    ];
    final count = asks.length;
    if (count == 0) return const SizedBox.shrink();
    final more = own.any((ask) => !widget.away.value.contains(ask.head.id));
    final names = {
      for (final AskCard(:head) in asks)
        head.thread == _here ? head.asker : head.threadTitle ?? head.asker,
    }.join(', ');
    return Flexible(
      flex: _open ? 1 : 0,
      child: Container(
        margin: const .symmetric(horizontal: WsMetrics.space4),
        decoration: dockedBox(ws, _open ? ws.surface : ws.raised),
        child: Material(
          type: .transparency,
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              Semantics(
                button: true,
                expanded: _open,
                child: InkWell(
                  key: const Key('waiting asks'),
                  onTap: () => setState(() => _open = !_open),
                  child: Padding(
                    padding: const .symmetric(horizontal: 10, vertical: 7),
                    child: Row(
                      spacing: WsMetrics.space3,
                      children: [
                        SmallIcon(LucideIcons.shield, ws.warning),
                        Text(
                          '$count ${more ? 'more ' : ''}'
                          '${count == 1 ? 'waits' : 'wait'} for you',
                          style: compactStyle(ws.text, WsMetrics.fwMedium),
                        ),
                        Expanded(
                          child: OneLine(
                            _open ? '' : names,
                            compactStyle(ws.textMuted),
                          ),
                        ),
                        SmallIcon(
                          _open ? LucideIcons.x : LucideIcons.chevronUp,
                          ws.textMuted,
                        ),
                      ],
                    ),
                  ),
                ),
              ),
              if (_open)
                Flexible(
                  child: SingleChildScrollView(
                    child: _AskRows(
                      asks,
                      open: (ask) =>
                          ask.head.thread == _here ? null : () => _go(ask),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class const _AskRows(
  final List<AskCard> asks, {
  super.key,
  required final VoidCallback? Function(AskCard ask) open,
  final String? unfolded,
}) extends StatefulWidget {
  @override
  State<_AskRows> createState() => _AskRowsState();
}

class _AskRowsState() extends State<_AskRows> {
  late String? _unfolded = widget.unfolded;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      for (final ask in widget.asks) ...[
        _row(ask.head, widget.open(ask), unfolded: ask.head.id == _unfolded),
        if (ask.head.id == _unfolded)
          AskList(
            key: ask.key,
            title: ask.head.title,
            onOpen: widget.open(ask),
            child: ask,
          ),
      ],
    ],
  );

  Widget _row(AskHead head, VoidCallback? open, {required bool unfolded}) {
    final ws = context.ws;
    final AskHead(:state, :id, :icon, :title, :asker, :askedMs) = head;
    final where = state.main != null || open == null
        ? 'This thread'
        : head.threadTitle ?? '';
    return Semantics(
      button: true,
      expanded: unfolded,
      child: InkWell(
        onTap: () => setState(() => _unfolded = unfolded ? null : id),
        hoverColor: ws.hover,
        child: Container(
          constraints: const BoxConstraints(minHeight: 36),
          padding: const .symmetric(horizontal: WsMetrics.space4),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              SmallIcon(icon, ws.warning),
              Expanded(
                child: Text.rich(
                  TextSpan(
                    text: '$title  ',
                    style: compactStyle(ws.text, WsMetrics.fwMedium),
                    children: [
                      TextSpan(
                        text: {
                          asker,
                          where,
                        }.where((part) => part.isNotEmpty).join(' · '),
                        style: compactStyle(ws.textMuted, .w400),
                      ),
                    ],
                  ),
                  maxLines: 1,
                  overflow: .ellipsis,
                ),
              ),
              if (askedMs != null)
                Text(
                  formatAgo(askedMs, state.clock()),
                  style: smallStyle(ws.textFaint),
                ),
              SmallIcon(
                unfolded ? LucideIcons.chevronUp : LucideIcons.chevronDown,
                ws.textMuted,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ThreadAsks(final SessionState state, final HostThread listed)
    extends StatefulWidget
    with AskCard {
  this : super(key: ValueKey(listed.key));

  @override
  AskHead get head {
    final HostThread(:key, :thread) = listed;
    final approval = thread.state == .pendingApproval;
    return AskHead(
      state: state,
      id: 'thread $key',
      icon: approval ? LucideIcons.shield : LucideIcons.messageCircleQuestion,
      title: approval ? 'Approval' : 'Question',
      asker: thread.agent?.title ?? '',
      thread: key,
      askedMs: thread.updatedMs,
    );
  }

  @override
  State<_ThreadAsks> createState() => _ThreadAsksState();
}

class _ThreadAsksState() extends State<_ThreadAsks> {
  late ThreadSession _thread = widget.state.watch(widget.listed);
  bool _read = false;

  @override
  void didUpdateWidget(_ThreadAsks old) {
    super.didUpdateWidget(old);
    if (identical(old.listed.host, widget.listed.host)) return;
    _thread.leave();
    _thread = widget.state.watch(widget.listed);
    _read = false;
  }

  @override
  void dispose() {
    _thread.leave();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: threadAsksOf(widget.state, _thread),
    builder: (context, _) {
      final _ThreadAsks(:state, :listed, :head) = widget;
      final open = AskList.of(context)?.onOpen;
      final asks = threadAsks(state, _thread);
      if (_read |= asks.isNotEmpty) {
        return _AskRows(
          key: ObjectKey(_thread),
          asks,
          open: (_) => open,
          unfolded: asks.firstOrNull?.head.id,
        );
      }
      return AgentAskCard(
        head,
        AgentAsk(
          box: [
            AskMuted(
              _thread.openFailed.value
                  ? '$openFailure.'
                  : _thread.session == null
                  ? 'Asking ${state.hostNameOf(listed.address)}…'
                  : 'This can only be answered in the thread.',
            ),
          ],
        ),
      );
    },
  );
}
