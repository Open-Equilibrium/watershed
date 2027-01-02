import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../after_build.dart';
import '../controls.dart';
import '../workspace/document_find.dart';
import '../diff/revert_dialog.dart';
import '../format.dart';
import '../found_text.dart';
import '../owns.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../theme/glass.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../while_shown.dart';
import 'agent_cards.dart';
import 'approval_ask.dart';
import 'background_work.dart';
import 'chat_find.dart';
import 'chat_settings.dart';
import 'chat_minimap.dart';
import 'chat_rows.dart';
import 'chat_item.dart';
import 'work_rows.dart';
import 'turn_rows.dart';
import 'git_actions.dart';
import 'held_list.dart';
import 'agent_chat.dart';
import 'input_lane.dart';
import 'limit_notice.dart';
import 'linked_thread_pane.dart';
import 'new_agent_page.dart';
import 'shown_chat.dart';
import 'start_page.dart';
import 'secret_ask.dart';
import 'thread_asks.dart';
import 'thread_problems.dart';
import 'waiting_asks.dart';
import 'worktree_setup.dart';

class const ChatView({
  super.key,
  required final SessionState state,
  final Widget? input,
  final ValueChanged<int>? onOpenDiff,
  final ValueChanged<String>? onOpenTerminal,
  final AgentCards? cards,
  final ValueNotifier<bool>? finding,
  final ChatSettingsController? chatSettings,
  final ValueChanged<String>? openCode,
}) extends StatefulWidget {
  @override
  State<ChatView> createState() => _ChatViewState();
}

class _ChatViewState() extends State<ChatView> with Owns, OnScreen {
  static const _revealJumps = 6;

  late final _scroll = own(ScrollController());

  late final _away = own(ValueNotifier(false));

  final _itemKeys = <int, _RowKey>{};

  ShownChat? _shown;
  Minimap? _minimap;
  var _known = 0;

  final _askKeys = <String, GlobalKey>{};
  late final _asksAway = own(ValueNotifier(const <String>{}));
  var _placingAsks = false;

  final _unfolded = <int>{};

  late final _field = own(TextEditingController());
  final _agentsFolded = <int>{};

  final _find = ChatFind();

  ({int item, double offset})? _stepped;
  FoundNear? _near;
  var _findsWhole = true;
  var _dropsEarlier = false;
  var _moved = false;
  var _seek = 0;
  Timer? _refind;
  ItemView? _growing;

  var _opened = false;

  void _search(String query, [FoundNear? near]) {
    final items = widget.state.thread.items.value;
    final top = _firstShown(items);
    _near = near;
    _moved = _dropsEarlier = false;
    setState(() {
      _find.search(
        query,
        items,
        (item) => items.indexOf(item) < top,
        near: near,
      );
      _findsWhole = widget.state.thread.isWhole;
    });
    _watchGrowing();
    if (near == null) {
      _reveal();
    } else {
      _revealNear();
    }
    _findEarlier();
  }

  void _revealNear() {
    final ThreadSession(:canLoadEarlier, :earlier) = widget.state.thread;
    if (!_find.isExact && canLoadEarlier && earlier.value != .failed) return;
    _near = null;
    if (!_moved) _reveal();
  }

  void _findEarlier() {
    if (_find.pattern == null) return;
    unawaited(widget.state.thread.loadEarlier());
  }

  void _earlierChanged() {
    final earlier = widget.state.thread.earlier.value;
    if (earlier == .failed && _near != null) _findLater();
    if (earlier != .more) return;
    _findEarlier();
    afterBuild(_loadAhead);
  }

  void _loadAhead() {
    final ThreadSession(:linked, :earlier) = widget.state.thread;
    if (linked != null || earlier.value != .more) return;
    if (_scroll.hasClients) {
      final position = _scroll.position;
      if (position.extentAfter >= position.viewportDimension) return;
    } else if (widget.state.agents.composing.value) {
      return;
    }
    unawaited(widget.state.thread.loadEarlier());
  }

  Future<bool> _loadUntil(bool Function(List<ItemView> items) reached) async {
    final seek = ++_seek;
    final thread = widget.state.thread;
    _dropsEarlier = false;
    while (thread.canLoadEarlier && !reached(thread.items.value)) {
      final loaded = await thread.loadEarlier();
      if (!mounted || seek != _seek) return false;
      if (loaded) continue;
      if (thread.earlier.value == .failed) {
        widget.state.notify(
          .warning,
          'Could not load earlier turns. Try again.',
        );
      }
      return false;
    }
    return true;
  }

  int _firstShown(List<ItemView> items) {
    final view = context.findRenderObject();
    if (view is! RenderBox) return 0;
    for (final (index, item) in items.indexed) {
      final row = _itemKeys[item.id]?.currentContext?.findRenderObject();
      if (row is RenderBox &&
          row.attached &&
          row.localToGlobal(Offset(0, row.size.height), ancestor: view).dy >
              0) {
        return index;
      }
    }
    return 0;
  }

  void _findAsked() {
    final thread = widget.state.thread;
    final asked = widget.state.findAsked.value;
    if (asked?.thread != thread.key || thread.items.value.isEmpty) return;
    widget.state.findAsked.value = null;
    _field.text = asked!.text;
    _search(asked.text, asked.near);
  }

  void _messageAsked() {
    final ThreadSession(:key, :session, :readingChat) = widget.state.thread;
    final asked = widget.state.messageAsked.value;
    if (asked?.thread != key || session == null || readingChat.value) return;
    widget.state.messageAsked.value = null;
    _opened = true;
    unawaited(_showMessage(asked!.message));
  }

  Future<void> _showMessage(String id) async {
    bool isNamed(ItemView item) => item.messageId == id;
    if (!await _loadUntil((items) => items.any(isNamed)) || !mounted) return;
    final items = widget.state.thread.items.value;
    final message = items.where(isNamed).firstOrNull;
    if (message == null) {
      widget.state.notify(
        .warning,
        'The message this link names is not in this thread.',
      );
      return;
    }
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (!mounted) return;
        setState(() => _unfolded.add(message.turn));
        unawaited(_showAtTop(message));
      })
      ..scheduleFrame();
  }

  void _step(int by) {
    _near = null;
    setState(() => _find.step(by));
    _reveal();
    _findEarlier();
  }

  void _reveal() {
    final item = _find.item;
    if (item == null) return;
    setState(() => _unfolded.add(item.turn));
    unawaited(_scrollToMatch(item));
  }

  Future<void> _scrollToMatch(ItemView item) async {
    await _scrollTo((shown) => shown.id == item.id);
    if (!mounted || _find.item?.id != item.id) return;
    await WidgetsBinding.instance.endOfFrame;
    final place = _find.place.key.currentContext?.findRenderObject();
    RenderParagraph? text;
    void visit(RenderObject child) =>
        child is RenderParagraph ? text ??= child : child.visitChildren(visit);
    if (place != null) visit(place);
    final shown = text;
    if (shown == null || !shown.attached || !_scroll.hasClients) return;
    final range = _find.place.range;
    final box = shown
        .getBoxesForSelection(
          TextSelection(baseOffset: range.start, extentOffset: range.end),
        )
        .firstOrNull;
    final view = RenderAbstractViewport.maybeOf(shown);
    if (box == null || view == null) return;
    final position = _scroll.position;
    position.jumpTo(
      view
          .getOffsetToReveal(shown, 0.5, rect: box.toRect())
          .offset
          .clamp(position.minScrollExtent, position.maxScrollExtent),
    );
  }

  void _watchGrowing() {
    _growing?.text.removeListener(_findLater);
    _growing = _find.pattern == null
        ? null
        : widget.state.thread.items.value
              .where((item) => item.turnEnd == null)
              .lastOrNull;
    _growing?.text.addListener(_findLater);
  }

  void _itemsChanged() {
    _pruneItemKeys();
    if (_find.pattern == null) return;
    _watchGrowing();
    _findLater();
  }

  void _findLater() => _refind ??= Timer(const Duration(milliseconds: 300), () {
    _refind = null;
    final isFirst = _find.item == null && !_findsWhole;
    final ThreadSession(:items, :isWhole) = widget.state.thread;
    setState(() {
      _find.refresh(items.value, near: _near);
      _findsWhole = isWhole;
    });
    if (_near != null) {
      _revealNear();
    } else if (isFirst && !_moved) {
      _reveal();
    }
  });

  void _closeFind() {
    _field.clear();
    _search('');
    widget.finding!.value = false;
    _dropsEarlier = true;
    _scrolled();
  }

  late final AppLifecycleListener _window;
  bool _visible = false;
  Object? _visited;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    watch(true);
  }

  @override
  void showing(bool shown) {
    _visible = shown;
    if (shown) _visit();
  }

  void _visit() {
    final thread = widget.state.thread;
    final session = thread.session;
    if (!_visible || session == null || thread.quiet) return;
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    if (lifecycle != null && lifecycle != AppLifecycleState.resumed) return;
    final visit = (session, thread.lastFinished);
    if (_visited == visit) return;
    _visited = visit;
    unawaited(session.visit().catchError((Object _) {}));
  }

  @override
  void initState() {
    super.initState();
    _window = AppLifecycleListener(
      onResume: () {
        _visited = null;
        _visit();
      },
    );
    listen(widget.state.thread.turns, _visit);
    listen(widget.state.scrollChatToEnd, _scrollToEnd);
    listen(widget.state.stepChat, _stepRequested);
    listen(widget.state.thread.items, _itemsChanged);
    listen(widget.state.thread.items, _findAsked);
    listen(widget.state.findAsked, _findAsked);
    listen(widget.state.thread.items, _messageAsked);
    listen(widget.state.messageAsked, _messageAsked);
    listen(widget.state.thread.earlier, _earlierChanged);
    _findAsked();
    _messageAsked();
    _scroll.addListener(_scrolled);
  }

  @override
  void dispose() {
    _window.dispose();
    _refind?.cancel();
    _growing?.text.removeListener(_findLater);
    super.dispose();
  }

  void _placeAsks() {
    if (_placingAsks) return;
    _placingAsks = true;
    afterBuild(() {
      _placingAsks = false;
      final view = context.findRenderObject()! as RenderBox;
      final end =
          view.size.height -
          (widget.input == null ? 0 : inputClearance) -
          WsMetrics.space6;
      bool away(GlobalKey? key) {
        final row = key?.currentContext?.findRenderObject();
        if (row is! RenderBox || !row.attached) return true;
        double at(double dy) =>
            row.localToGlobal(Offset(0, dy), ancestor: view).dy;
        return !(at(row.size.height) > WsMetrics.space6 && at(0) < end);
      }

      final SessionState(:thread) = widget.state;
      final now = {
        for (final MapEntry(:key, :value) in _askKeys.entries)
          if (away(value)) key,
        for (final item in thread.items.value)
          if (eventAsk(widget.state, thread, item) case final ask?)
            if (away(_itemKeys[item.id])) ask.head.id,
      };
      if (!setEquals(now, _asksAway.value)) _asksAway.value = now;
    });
  }

  void _scrolled() {
    _placeAsks();
    _away.value = _scroll.hasClients && _scroll.offset > 1;
    if (_scroll.hasClients && _scroll.position.userScrollDirection != .idle) {
      _moved = true;
    }
    if (_dropsEarlier && !_away.value) {
      _dropsEarlier = false;
      unawaited(widget.state.thread.dropEarlier());
    } else {
      _loadAhead();
    }
  }

  void _scrollToEnd() {
    if (!_scroll.hasClients) return;
    unawaited(
      _scroll.animateTo(
        0,
        duration: WsMetrics.motionPanel,
        curve: Curves.easeOut,
      ),
    );
  }

  void _pruneItemKeys() {
    final items = widget.state.thread.items.value;
    final before = _known;
    _known = items.length;
    if (_known >= before) return;
    final ids = {for (final item in items) item.id};
    _itemKeys.removeWhere((id, _) => !ids.contains(id));
  }

  void _openAtLastMessage(List<ItemView> items) {
    if (_opened || widget.state.thread.readingChat.value) return;
    _opened = true;
    if (widget.chatSettings?.value.openAtLastMessage ?? false) {
      afterBuild(() => unawaited(_showLastMessage()));
    }
  }

  Future<void> _showLastMessage() async {
    bool isMessage(ItemView item) => item.kind == .userMessage;
    if (!await _loadUntil((items) => items.any(isMessage)) || !mounted) return;
    final items = widget.state.thread.items.value;
    if (items.where(isMessage).lastOrNull case final last?) {
      await _showAtTop(last);
    }
  }

  Future<void> _showAtTop(ItemView message) async {
    await _scrollTo((item) => item.id == message.id, alignment: 1);
    if (!mounted || !_scroll.hasClients || _scroll.offset <= 0) return;
    _scroll.jumpTo(
      math.min(
        _scroll.offset + WsMetrics.space5,
        _scroll.position.maxScrollExtent,
      ),
    );
  }

  void _stepRequested() {
    final by = widget.state.stepChat.value;
    if (by == null) return;
    widget.state.stepChat.value = null;
    unawaited(by < 0 ? _stepBack() : _stepForward());
  }

  Future<void> _stepBack() async {
    final found = await _loadUntil((_) => _promptBeside(-1) != null);
    if (!found || !mounted) return;
    final prompt = _promptBeside(-1) ?? _prompts.firstOrNull;
    if (prompt != null) await _stepTo(prompt);
  }

  Future<void> _stepForward() async {
    final prompt = _promptBeside(1);
    if (prompt == null) {
      _scrollToEnd();
    } else {
      await _stepTo(prompt);
    }
  }

  Future<void> _stepTo(ItemView prompt) async {
    await _scrollTo((item) => item.id == prompt.id);
    if (!mounted || !_scroll.hasClients) return;
    _stepped = (item: prompt.id, offset: _scroll.offset);
  }

  List<ItemView> get _prompts => [
    for (final item in widget.state.thread.items.value)
      if (item.kind == .userMessage) item,
  ];

  ItemView? _promptBeside(int by) {
    final items = widget.state.thread.items.value;
    final prompts = _prompts;
    final stepped = _stepped;
    if (stepped != null &&
        _scroll.hasClients &&
        _scroll.offset == stepped.offset) {
      final at = prompts.indexWhere((item) => item.id == stepped.item);
      if (at >= 0) {
        return at + by < 0 ? null : prompts.elementAtOrNull(at + by);
      }
    }
    final view = context.findRenderObject();
    if (view is! RenderBox) return null;
    final middle = view.size.height / 2;
    final first = _firstShown(items);
    bool above(ItemView item) {
      final row = _itemKeys[item.id]?.currentContext?.findRenderObject();
      return row is RenderBox && row.attached
          ? row.localToGlobal(Offset(0, row.size.height), ancestor: view).dy <
                middle
          : items.indexOf(item) < first;
    }

    return by < 0
        ? prompts.where(above).lastOrNull
        : prompts.where((item) => !above(item)).firstOrNull;
  }

  Future<void> _scrollToTurn(int turn) async {
    bool startsBy(ItemView first) =>
        first.turn < turn || first.turn == turn && first.kind == .userMessage;
    final found = await _loadUntil(
      (items) => items.isNotEmpty && startsBy(items.first),
    );
    if (found) await _scrollTo((item) => item.turn == turn);
  }

  List<PromptMark> _marks(ThreadSession thread, List<ItemView> prompts) {
    final first = thread.isWhole ? null : thread.items.value.firstOrNull?.turn;
    final known = prompts.firstOrNull?.turn;
    return [
      if (first != null)
        for (final turn in thread.turns.value)
          if (turn.number <= first &&
              turn.number != known &&
              turn.prompt.isNotEmpty)
            (turn: turn.number, text: turn.prompt),
      for (final prompt in prompts)
        (turn: prompt.turn, text: prompt.text.value),
    ];
  }

  Minimap _minimapOf(List<PromptMark> marks, {required bool persistent}) {
    final before = _minimap;
    return before != null &&
            before.persistent == persistent &&
            listEquals(before.prompts, marks)
        ? before
        : _minimap = Minimap(
            prompts: marks,
            persistent: persistent,
            onJump: (prompt) => unawaited(_scrollToTurn(prompt.turn)),
          );
  }

  Future<void> _scrollTo(
    bool Function(ItemView item) wanted, {
    double alignment = 0.5,
  }) async {
    for (var jump = 0; jump < _revealJumps; jump++) {
      final index = widget.state.thread.items.value.indexWhere(wanted);
      if (index < 0 || !mounted) return;
      final built =
          _itemKeys[widget.state.thread.items.value[index].id]?.currentContext;
      if (built != null && built.mounted) {
        await Scrollable.ensureVisible(built, alignment: alignment);
        return;
      }
      _jumpNear(index, widget.state.thread.items.value.length);
      await WidgetsBinding.instance.endOfFrame;
    }
  }

  void _jumpNear(int index, int count) {
    if (!_scroll.hasClients) return;
    final position = _scroll.position;
    final average =
        (position.maxScrollExtent + position.viewportDimension) / count;
    final newer = (count - 1 - index) * average;
    _scroll.jumpTo(
      (newer - position.viewportDimension / 2)
          .clamp(0.0, position.maxScrollExtent)
          .toDouble(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    final thread = state.thread;
    final pill = ValueListenableBuilder(
      valueListenable: _away,
      builder: (context, away, _) => away
          ? _ScrollToEnd(state: state, onPressed: _scrollToEnd)
          : const SizedBox.shrink(),
    );
    return InputLane(
      input: switch (widget.input) {
        final input? => WaitingAsks(
          state: state,
          cards: widget.cards,
          away: _asksAway,
          child: input,
        ),
        null => null,
      },
      above: widget.input == null ? null : pill,
      child: Column(
        children: [
          if (thread.linked == null)
            ThreadProblems(key: ObjectKey(thread), state: state),
          Expanded(
            child: WhileShown(
              listenable: .merge([
                thread.items,
                thread.readingChat,
                thread.starting,
                threadAsksOf(state, thread),
                state.agents.mentions,
                state.agents.changes,
                state.agents.composing,
                thread.turns,
                thread.activity,
                ?widget.cards?.changes,
                ?widget.chatSettings,
              ]),
              builder: (context) {
                final linked = thread.linked;
                final activity = thread.activity.value;
                final limit = linked == null ? activity.limit : null;
                final limited = {...?limit?.items};
                final shown = _shown = .read(
                  _shown,
                  spans: thread.items.value.parts,
                  visibility: widget.chatSettings?.value.toolCalls ?? .showAll,
                  limited: limited,
                  linked: linked != null,
                  whole: thread.isWhole,
                  turns: thread.turns.value,
                  unfolded: _unfolded,
                  mentions: state.agents.mentions.value,
                  changes: [
                    for (final change in state.agents.changes.value)
                      if (change.shownIn == thread.session?.id) change,
                  ],
                  visited: state.agents.open.value == null
                      ? null
                      : thread.lastVisit.value,
                );
                final items = shown.items;
                if (state.agents.composing.value) {
                  return NewAgentPage(state: state);
                }
                final key = thread.session == null ? null : thread.key;
                final asks = [
                  ...threadAsks(state, thread).whereType<ApprovalAsk>(),
                  if (key != null) ...?widget.cards?.asksOf(key),
                  ...threadAsks(state, thread).whereType<SecretAsk>(),
                ];
                final asked = {for (final ask in asks) ask.head.id};
                _askKeys.removeWhere((id, _) => !asked.contains(id));
                _placeAsks();
                Widget askColumn(Widget? then) => Column(
                  mainAxisSize: .min,
                  crossAxisAlignment: .stretch,
                  spacing: WsMetrics.space4,
                  children: [
                    for (final ask in asks)
                      KeyedSubtree(
                        key: _askKeys.putIfAbsent(ask.head.id, GlobalKey.new),
                        child: ask,
                      ),
                    ?then,
                  ],
                );
                if (items.isEmpty) {
                  if (asks.isNotEmpty) {
                    return SingleChildScrollView(
                      padding: const .all(WsMetrics.space4),
                      child: askColumn(null),
                    );
                  }
                  if (linked != null || !thread.isWhole) {
                    return Align(
                      alignment: .topCenter,
                      child: EarlierTurnsRow(thread),
                    );
                  }
                  final loading = thread.newAgent
                      ? thread.starting.value
                      : thread.session != null && thread.readingChat.value;
                  return loading
                      ? const Padding(
                          padding: .only(top: WsMetrics.space5),
                          child: Align(
                            alignment: .topCenter,
                            child: LoadingRow(),
                          ),
                        )
                      : StartPage(state: state);
                }
                _openAtLastMessage(items);
                final working = thread.turns.value
                    .where((turn) => turn.status == .running)
                    .lastOrNull;
                final workingTurn = working?.number.toInt();
                final setup = linked == null ? activity.setup : null;
                final phase = shown.compacting
                    ? null
                    : setupHoldsAgent(setup)
                    ? RunPhase.preparingWorktree
                    : activity.phase;
                final agents = workingTurn == null
                    ? null
                    : activeAgents(shown.itemsAround(workingTurn), workingTurn);
                final agentsFolded =
                    agents != null && _agentsFolded.contains(workingTurn);
                final rows = agentsFolded
                    ? shown.rowsFoldingAgents(workingTurn!)
                    : shown.rows;
                final waiting =
                    thread.request.value != null ||
                    thread.secretRequest.value != null;
                final last = items.lastWhere(
                  (item) => item.turnEnd == null,
                  orElse: () => items.last,
                );
                final live = workingTurn == last.turn;
                WorkGroup group(List<ItemView> row) => WorkGroup(
                  items: row,
                  root: thread.root,
                  output: thread.commandOutput,
                  live: live && identical(row.last, last),
                  waiting: waiting,
                );
                final thinking =
                    working != null &&
                    phase == null &&
                    !agentsFolded &&
                    !waiting &&
                    !(live && (isWork(last) || isCompacting(last))) &&
                    !(last.kind == .assistantMessage &&
                        last.turnEnd == null &&
                        last.outcome.value == null);
                final showsWorking =
                    phase != null ||
                    (workingTurn != null &&
                        !onlyCompacts(
                          shown.itemsAround(workingTurn),
                          workingTurn,
                        ));
                final background =
                    setup != null && setup.handedOff && setup.phase == .running
                    ? setup
                    : null;
                final prompts = shown.prompts;
                final marks = _marks(thread, prompts);
                final setupAfter =
                    setup != null &&
                        setup.handedOff &&
                        background == null &&
                        marks.length == 1
                    ? prompts.singleOrNull?.id
                    : null;
                Widget setupCard(WorktreeSetup setup) => WorktreeSetupCard(
                  setup: setup,
                  root: thread.root,
                  onCancel: setup.handedOff
                      ? null
                      : () => unawaited(thread.cancelSetup()),
                  onOpenTerminal: widget.onOpenTerminal,
                );
                final workingRow = showsWorking
                    ? WorkingRow(
                        trailing: background == null
                            ? null
                            : BackgroundSetupChip(
                                setup: background,
                                onOpenTerminal: widget.onOpenTerminal,
                              ),
                        startedMs: working?.startedMs?.toInt(),
                        phase: phase,
                        agents: agents,
                        open: !agentsFolded,
                        onToggle: () => setState(
                          () => agentsFolded
                              ? _agentsFolded.remove(workingTurn)
                              : _agentsFolded.add(workingTurn!),
                        ),
                        awaiting: switch (thread.request.value ??
                            thread.secretRequest.value) {
                          null => null,
                          final request when request.approval != null =>
                            'Waiting for approval',
                          _ => 'Waiting for input',
                        },
                      )
                    : null;
                final above = [
                  if (asks.isNotEmpty) askColumn(workingRow),
                  if (limit != null)
                    LimitNotice(state: state, limit: limit, asking: waiting),
                  if (activity.background.isNotEmpty && linked == null)
                    BackgroundWork(
                      tasks: activity.background,
                      onStop: working == null ? thread.stop : null,
                    ),
                  if (setup != null &&
                      setupAfter == null &&
                      !(background != null && showsWorking))
                    setupCard(setup),
                  if (asks.isEmpty) ?workingRow,
                  if (thinking)
                    ThinkingRow(
                      label: switch (subagentsAtTail(items)) {
                        0 => 'Thinking',
                        1 => 'Waiting on a subagent',
                        final count =>
                          'Waiting on ${plural(count, 'subagent')}',
                      },
                    ),
                  if (key != null) ...[
                    ...?widget.cards?.linesOf(key),
                    if (linked == null)
                      ...endedAsks(state, (_, ended) => ended.thread == key),
                  ],
                ];
                final offset = above.length;
                final older = linked != null || !thread.isWhole ? 1 : 0;
                return LayoutBuilder(
                  builder: (context, box) => Stack(
                    children: [
                      Align(
                        alignment: .topCenter,
                        child: HeldList.builder(
                          controller: _scroll,
                          onMetrics: _scrolled,
                          findChildIndexCallback: (key) {
                            final at = key is _RowKey
                                ? shown.rowOf(key.item, rows)
                                : null;
                            return at == null
                                ? null
                                : offset + rows.length - 1 - at;
                          },
                          padding: .only(
                            left: WsMetrics.space4,
                            right: WsMetrics.space4,
                            top: WsMetrics.space5,
                            bottom:
                                (widget.input == null ? 0 : inputClearance) +
                                WsMetrics.space1 +
                                _ScrollToEnd.height +
                                WsMetrics.space5,
                          ),
                          itemCount: rows.length + offset + older,
                          itemBuilder: (context, index) {
                            if (index < offset) {
                              return Center(
                                child: SizedBox(
                                  width: context.look.chatWidth.width,
                                  child: Padding(
                                    padding: const .only(
                                      bottom: WsMetrics.space4,
                                    ),
                                    child: above[index],
                                  ),
                                ),
                              );
                            }
                            if (index == rows.length + offset) {
                              return EarlierTurnsRow(thread);
                            }
                            final at = rows.length - 1 - (index - offset);
                            final row = rows[at];
                            final item = row.first;
                            final before = at > 0 ? rows[at - 1] : null;
                            final continuesSteer =
                                before != null &&
                                before.length == 1 &&
                                before.first.kind == .userMessage &&
                                before.first.steer.value != null &&
                                item.steer.value != null;
                            final part = shown.parts[rows.partAt(at)];
                            final fold = part.folds[item.id];
                            return Center(
                              key: _itemKeys.putIfAbsent(
                                item.id,
                                () => _RowKey(item),
                              ),
                              child: SizedBox(
                                width: context.look.chatWidth.width,
                                child: Padding(
                                  padding: const .only(
                                    bottom: WsMetrics.space4,
                                  ),
                                  child: RepaintBoundary(
                                    child: Column(
                                      crossAxisAlignment: .stretch,
                                      children: [
                                        if (fold != null)
                                          TurnFold(
                                            label: fold.label,
                                            open: fold.open,
                                            onToggle: () => setState(
                                              () => fold.open
                                                  ? _unfolded.remove(item.turn)
                                                  : _unfolded.add(item.turn),
                                            ),
                                          ),
                                        if (fold == null || fold.open) ...[
                                          if (row.length > 1)
                                            group(row)
                                          else ...[
                                            if (shown.divider == item.id)
                                              const ChatDivider(
                                                label: 'Since your last visit',
                                              ),
                                            if (item.freshSession)
                                              const ChatDivider(
                                                label: 'New session',
                                                icon: LucideIcons.eraser,
                                              ),
                                            if (item.routine != null)
                                              RoutineHeading(
                                                state: state,
                                                item: item,
                                              ),
                                            switch (item.turnEnd) {
                                              final turn? => GitStatusBuilder(
                                                state: state,
                                                builder: (git) => TurnChanges(
                                                  turn: turn,
                                                  onOpenDiff:
                                                      !git.gitThread ||
                                                          widget.onOpenDiff ==
                                                              null
                                                      ? null
                                                      : () =>
                                                            widget.onOpenDiff!(
                                                              turn.number,
                                                            ),
                                                  onRevert: () => unawaited(
                                                    confirmRevert(
                                                      context,
                                                      thread,
                                                      turn.number,
                                                    ),
                                                  ),
                                                ),
                                              ),
                                              null when isWork(item) => group(
                                                row,
                                              ),
                                              null => FoundText(
                                                pattern: _find.pattern,
                                                active: _find.activeIn(item),
                                                place: _find.place,
                                                child: ItemTile(
                                                  item: item,
                                                  state: state,
                                                  workspace:
                                                      widget.cards?.workspace,
                                                  openCode: widget.openCode,
                                                  replyPlace:
                                                      part.replies[item.id],
                                                  continuesSteer:
                                                      continuesSteer,
                                                ),
                                              ),
                                            },
                                          ],
                                          if (setupAfter == item.id)
                                            Padding(
                                              padding: const .only(
                                                top: WsMetrics.space4,
                                              ),
                                              child: setupCard(setup!),
                                            ),
                                          if (part.lastOfTurn.contains(
                                            row.last.id,
                                          ))
                                            AgentTurnLines(
                                              state: state,
                                              turn: item.turn,
                                            ),
                                          if (shown.changesAfter[row.last.id]
                                              case final changes?)
                                            AgentChangeLines(
                                              state: state,
                                              changes: changes,
                                            ),
                                          for (final mention
                                              in shown.mentionsAfter[row
                                                      .last
                                                      .id] ??
                                                  const [])
                                            MentionBlock(
                                              state: state,
                                              mention: mention,
                                            ),
                                        ],
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                            );
                          },
                        ),
                      ),
                      if (widget.input == null)
                        Positioned(
                          left: 0,
                          right: 0,
                          bottom: WsMetrics.space1,
                          child: Center(child: pill),
                        ),
                      Positioned(
                        top: WsMetrics.space5,
                        bottom: widget.input == null
                            ? WsMetrics.space5
                            : inputClearance,
                        left: WsMetrics.space2,
                        width: WsMetrics.space7,
                        child: _minimapOf(
                          marks,
                          persistent:
                              (box.maxWidth - context.look.chatWidth.width) /
                                  2 >=
                              Minimap.gutter,
                        ),
                      ),
                      Positioned(
                        top: WsMetrics.space4,
                        right: WsMetrics.space5,
                        child: ValueListenableBuilder(
                          valueListenable: widget.finding ?? _never,
                          builder: (context, finding, _) => finding
                              ? DocumentFind(
                                  controller: _field,
                                  autofocus: true,
                                  hint: 'Find in thread',
                                  closeTooltip: 'Close find',
                                  matches: _find.count == 0 && !_findsWhole
                                      ? null
                                      : _find.count,
                                  label: _find.label(whole: _findsWhole),
                                  onQuery: _search,
                                  onStep: _step,
                                  onClose: _closeFind,
                                )
                              : const SizedBox.shrink(),
                        ),
                      ),
                    ],
                  ),
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}

final _never = ValueNotifier(false);

class _RowKey(final ItemView item) extends LabeledGlobalKey {
  this : super(null);
}

class const _ScrollToEnd({
  required final SessionState state,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  static const height = 28.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = compactStyle(ws.text);
    return ListenableBuilder(
      listenable: state.thread.queued,
      builder: (context, _) {
        final queued = state.thread.queued.value.length;
        return Glass(
          child: Material(
            type: .transparency,
            child: InkButton(
              key: const Key('scroll to end'),
              onTap: onPressed,
              child: Container(
                height: height,
                padding: const .symmetric(horizontal: WsMetrics.space4),
                child: Row(
                  mainAxisSize: .min,
                  spacing: WsMetrics.space2,
                  children: [
                    Icon(
                      LucideIcons.chevronDown,
                      size: 14,
                      color: ws.textMuted,
                    ),
                    Text('Scroll to end', style: style),
                    if (queued > 0)
                      Text(
                        '· $queued queued',
                        style: style.copyWith(color: ws.textMuted),
                      ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
