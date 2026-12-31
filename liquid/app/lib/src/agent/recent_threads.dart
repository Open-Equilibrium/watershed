import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'threads_section.dart';

const _limit = 10;
const _hold = Duration(milliseconds: 200);

class RecentThreads({
  required final SessionState state,
  required final bool Function() showsThread,
  required final ValueChanged<HostThread> onOpen,
}) extends ChangeNotifier {
  this {
    state.open.addListener(visited);
    _moves = state.threadMoves.listen((move) {
      final to = move.to;
      if (to == null) return;
      final at = _visits.indexOf(move.from);
      if (at >= 0) _visits[at] = to;
    });
  }

  final _visits = <ThreadKey>[];
  late final StreamSubscription<ThreadMove> _moves;
  Timer? _showing;

  List<HostThread>? _order;
  var _at = 0;
  var _covered = false;
  var _listed = false;

  bool get stepping => _order != null;

  bool get listed => _listed;

  List<HostThread> get order => _order ?? const [];

  int get at => _at;

  bool isCurrent(int index) => index == 0 && !_covered;

  void visited() {
    if (!showsThread()) return;
    final key = state.open.value;
    _visits
      ..remove(key)
      ..insert(0, key);
  }

  ({List<HostThread> threads, int visited}) _recent() {
    final known = {
      for (final listed in state.recent.value)
        if (!listed.thread.archived) state.keyOf(listed): listed,
    };
    final threads = [for (final key in _visits) ?known.remove(key)];
    final visited = threads.length;
    if (visited < _limit) {
      final shown = {for (final it in sidebarThreads(state)) state.keyOf(it)};
      final others =
          [
            for (final MapEntry(:key, :value) in known.entries)
              if (shown.contains(key)) value,
          ]..sort(
            (a, b) =>
                (b.thread.updatedMs ?? 0).compareTo(a.thread.updatedMs ?? 0),
          );
      threads.addAll(others.take(_limit - visited));
    }
    return (threads: threads, visited: visited);
  }

  void step(int by, {required bool held}) {
    if (_order case final order?) {
      _at = (_at + by) % order.length;
      return _show();
    }
    final (:threads, visited: own) = _recent();
    final covered =
        threads.isEmpty || !showsThread() || !state.isOpenThread(threads.first);
    if (threads.isEmpty || (threads.length == 1 && !covered)) return;
    _order = threads;
    _covered = covered;
    _at = covered
        ? 0
        : by > 0
        ? 1
        : (own >= 2 ? own : threads.length) - 1;
    if (!held) return commit();
    _showing = Timer(_hold, _show);
  }

  void _show() {
    _listed = true;
    notifyListeners();
  }

  void commit() => choose(_at);

  void choose(int index) {
    final chosen = isCurrent(index) ? null : order.elementAtOrNull(index);
    cancel();
    if (chosen == null) return;
    final now = state.listedThread(chosen.thread.id, chosen.host);
    if (now != null && !now.thread.archived) onOpen(now);
  }

  void cancel() {
    if (_order == null) return;
    _showing?.cancel();
    _order = null;
    _listed = false;
    notifyListeners();
  }

  void key(KeyEvent event) {
    final controls = {
      LogicalKeyboardKey.controlLeft,
      LogicalKeyboardKey.controlRight,
      LogicalKeyboardKey.control,
    };
    if (event is KeyUpEvent) {
      if (controls.contains(event.logicalKey)) commit();
      return;
    }
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return;
    final keyboard = HardwareKeyboard.instance;
    if (event.logicalKey == .escape) return cancel();
    if (!keyboard.isControlPressed) return commit();
    if (event.logicalKey == .tab) {
      return step(keyboard.isShiftPressed ? -1 : 1, held: true);
    }
    if (event.logicalKey == .enter) commit();
  }

  @override
  void dispose() {
    _showing?.cancel();
    state.open.removeListener(visited);
    unawaited(_moves.cancel());
    super.dispose();
  }
}

class const RecentThreadList({super.key, required final RecentThreads threads})
    extends StatelessWidget {
  static const _width = 560.0;
  static const _top = 64.0;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: threads,
    builder: (context, _) => threads.listed
        ? Stack(
            children: [
              Positioned.fill(
                child: Listener(
                  behavior: .opaque,
                  onPointerDown: (_) => threads.cancel(),
                ),
              ),
              Align(
                alignment: .topCenter,
                child: Padding(
                  padding: const .only(top: _top),
                  child: _card(context),
                ),
              ),
            ],
          )
        : const SizedBox.shrink(),
  );

  Widget _card(BuildContext context) {
    final ws = context.ws;
    return FloatingPanel(
      key: const Key('recent threads'),
      width: _width,
      constraints: const BoxConstraints(maxHeight: 520),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const .all(WsMetrics.space3),
            child: Text('Recent threads', style: smallStyle(ws.textFaint)),
          ),
          Flexible(
            child: SingleChildScrollView(
              padding: const .symmetric(horizontal: WsMetrics.space2),
              child: Column(
                children: [
                  for (final (index, listed) in threads.order.indexed)
                    _Row(
                      key: ValueKey(listed.thread.id),
                      listed: listed,
                      threads: threads,
                      index: index,
                    ),
                ],
              ),
            ),
          ),
          Padding(
            padding: const .all(WsMetrics.space3),
            child: Row(
              spacing: WsMetrics.space4,
              children: [
                Text(
                  '${controlLeads ? 'Ctrl' : '⌃'}  Release to open',
                  style: smallStyle(ws.textFaint),
                ),
                Text('esc  Cancel', style: smallStyle(ws.textFaint)),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class const _Row({
  super.key,
  required final HostThread listed,
  required final RecentThreads threads,
  required final int index,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final state = threads.state;
    final chosen = index == threads.at;
    final updated = listed.thread.updatedMs;
    final project = state.isNoProject(listed)
        ? 'No project'
        : projectName(listed.root);
    final place = '$project · ${state.hostNameOf(listed.address)}';
    final trailing = threads.isCurrent(index)
        ? 'Current'
        : updated == null
        ? ''
        : formatAgo(updated, state.clock());
    final label = [
      listed.thread.title,
      place,
      if (trailing.isNotEmpty) trailing,
      '${index + 1} of ${threads.order.length}',
    ].join(', ');
    return Told(
      chosen ? label : '',
      live: false,
      child: Semantics(
        selected: chosen,
        liveRegion: chosen,
        button: true,
        label: label,
        excludeSemantics: true,
        onTap: () => threads.choose(index),
        child: GestureDetector(
          behavior: .opaque,
          onTap: () => threads.choose(index),
          onSecondaryTap: () => threads.choose(index),
          child: _InView(
            active: chosen,
            child: Container(
              decoration: roundedBox(chosen ? ws.selected : Colors.transparent),
              padding: const .all(WsMetrics.space2),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  Row(
                    spacing: WsMetrics.space3,
                    children: [
                      Expanded(
                        child: OneLine(listed.thread.title, uiStyle(ws.text)),
                      ),
                      Text(trailing, style: smallStyle(ws.textFaint)),
                    ],
                  ),
                  OneLine(place, smallStyle(ws.textMuted)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class const _InView({required final bool active, required final Widget child})
    extends StatefulWidget {
  @override
  State<_InView> createState() => _InViewState();
}

class _InViewState() extends State<_InView> {
  @override
  void didUpdateWidget(_InView old) {
    super.didUpdateWidget(old);
    if (!widget.active || old.active) return;
    afterBuild(() {
      for (final policy in [
        ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        ScrollPositionAlignmentPolicy.keepVisibleAtStart,
      ]) {
        unawaited(Scrollable.ensureVisible(context, alignmentPolicy: policy));
      }
    });
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
