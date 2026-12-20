import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../workspace/document_find.dart';
import '../diff/revert_dialog.dart';
import '../format.dart';
import '../rust/api/events.dart';
import '../rust/api/thread.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../theme/glass.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import '../workspace/section/section_paragraph.dart' show markedStyle;
import '../workspace/workspace_state.dart';
import 'agent_cards.dart';
import 'app_embed.dart';
import 'chat_settings.dart';
import 'citation_text.dart';
import 'git_actions.dart';
import 'html_render.dart';
import 'html_render_webkit.dart';
import 'agent_chat.dart';
import 'input_lane.dart';
import 'plan_card.dart';
import 'new_agent_page.dart';
import 'secret_card.dart';
import 'sent_text.dart';
import 'start_page.dart';
import 'task_list_row.dart';

class ChatView extends StatefulWidget {
  const ChatView({
    super.key,
    required this.state,
    this.input,
    this.onOpenDiff,
    this.cards,
    this.finding,
    this.chatSettings,
    this.openCode,
  });

  final SessionState state;

  final ValueChanged<String>? openCode;

  final ChatSettingsController? chatSettings;

  final ValueChanged<int>? onOpenDiff;

  final Widget? input;

  final AgentCards? cards;

  final ValueNotifier<bool>? finding;

  @override
  State<ChatView> createState() => _ChatViewState();
}

class _ChatViewState extends State<ChatView> {
  static const _revealJumps = 6;

  final _scroll = ScrollController();

  final _away = ValueNotifier(false);

  final _itemKeys = <int, GlobalKey>{};

  final _secrets = <BridgeRequest>[];

  final _unfolded = <int>{};

  var _query = '';
  var _hits = const <ItemView>[];
  var _hit = 0;

  void _search(String query) => setState(() {
    final needle = query.toLowerCase();
    _query = query;
    _hits = needle.isEmpty
        ? const []
        : [
            for (final item in widget.state.thread.items.value)
              if (item.text.value.toLowerCase().contains(needle)) item,
          ];
    _hit = 0;
    _reveal();
  });

  void _step(int by) {
    if (_hits.isEmpty) return;
    setState(() => _hit = (_hit + by) % _hits.length);
    _reveal();
  }

  void _reveal() {
    if (_hits.isNotEmpty) unawaited(_scrollTo(_hits[_hit].turn));
  }

  String get _count => _hits.isEmpty
      ? (_query.isEmpty ? '' : 'No results')
      : '${_hit + 1} of ${_hits.length}';

  @override
  void initState() {
    super.initState();
    widget.state.scrollChatTo.addListener(_scrollRequested);
    widget.state.thread.items.addListener(_pruneItemKeys);
    widget.state.thread.secretRequest.addListener(_secretAsked);
    _secretAsked();
    _scroll.addListener(_scrolled);
  }

  @override
  void dispose() {
    widget.state.scrollChatTo.removeListener(_scrollRequested);
    widget.state.thread.items.removeListener(_pruneItemKeys);
    widget.state.thread.secretRequest.removeListener(_secretAsked);
    _scroll.removeListener(_scrolled);
    _scroll.dispose();
    _away.dispose();
    super.dispose();
  }

  void _secretAsked() {
    final request = widget.state.thread.secretRequest.value;
    if (request != null && _secrets.every((known) => known.id != request.id)) {
      _secrets.add(request);
    }
  }

  void _scrolled() => _away.value = _scroll.hasClients && _scroll.offset > 1;

  void _scrollToEnd() => unawaited(
    _scroll.animateTo(
      0,
      duration: WsMetrics.motionPanel,
      curve: Curves.easeOut,
    ),
  );

  void _pruneItemKeys() {
    final ids = {for (final item in widget.state.thread.items.value) item.id};
    _itemKeys.removeWhere((id, _) => !ids.contains(id));
  }

  void _scrollRequested() {
    final turn = widget.state.scrollChatTo.value;
    if (turn == null) return;
    widget.state.scrollChatTo.value = null;
    unawaited(_scrollTo(turn));
  }

  Future<void> _scrollTo(int turn) async {
    for (var jump = 0; jump < _revealJumps; jump++) {
      final index = widget.state.thread.items.value.indexWhere(
        (item) => item.turn == turn,
      );
      if (index < 0 || !mounted) return;
      final built =
          _itemKeys[widget.state.thread.items.value[index].id]?.currentContext;
      if (built != null && built.mounted) {
        await Scrollable.ensureVisible(built, alignment: 0.5);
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
    final pill = ValueListenableBuilder(
      valueListenable: _away,
      builder: (context, away, _) => away
          ? _ScrollToEnd(state: state, onPressed: _scrollToEnd)
          : const SizedBox.shrink(),
    );
    return InputLane(
      input: widget.input,
      above: widget.input == null ? null : pill,
      child: ListenableBuilder(
        listenable: Listenable.merge([
          state.thread.items,
          state.thread.readingChat,
          state.thread.starting,
          state.thread.request,
          state.thread.requests,
          state.thread.secretRequest,
          state.agents.mentions,
          state.agents.composing,
          state.thread.turns,
          ?widget.cards?.changes,
          ?widget.chatSettings,
        ]),
        builder: (context, _) {
          final pending = {
            for (final request in state.thread.requests.value) request.id,
          };
          final items = [
            for (final item in _shown(
              state.thread.items.value,
              widget.chatSettings?.value.toolCalls ??
                  ToolCallVisibility.showAll,
            ))
              if (item.kind != BridgeItemKind.approvalRequest ||
                  pending.contains(item.requestId))
                item,
          ];
          if (state.agents.composing.value) return NewAgentPage(state: state);
          if (items.isEmpty) {
            final loading = state.thread.newAgent
                ? state.thread.starting.value
                : state.thread.session != null &&
                      state.thread.readingChat.value;
            return loading
                ? const Padding(
                    padding: EdgeInsets.only(top: WsMetrics.space5),
                    child: Align(
                      alignment: Alignment.topCenter,
                      child: LoadingRow(),
                    ),
                  )
                : StartPage(state: state);
          }
          final extras = agentExtras(state, items);
          final replies = _replyPlaces(items, {
            for (final turn in state.thread.turns.value)
              if (turn.status == BridgeTurnStatus.running) turn.number.toInt(),
          });
          final (:rows, :folds) = _folded(
            _rows(items, extras),
            extras,
            state.thread.turns.value,
            _unfolded,
          );
          final working = state.thread.turns.value
              .where((turn) => turn.status == BridgeTurnStatus.running)
              .lastOrNull;
          final above = [
            if (_secrets.isNotEmpty)
              Column(
                spacing: WsMetrics.space4,
                children: [
                  for (final request in _secrets)
                    SecretCard(
                      key: ValueKey(request.id),
                      state: state,
                      request: request,
                    ),
                ],
              ),
            if (working != null)
              WorkingRow(
                startedMs: working.startedMs?.toInt(),
                awaiting: switch (state.thread.request.value ??
                    state.thread.secretRequest.value) {
                  null => null,
                  final request when request.approval != null =>
                    'Waiting for approval',
                  _ => 'Waiting for input',
                },
              ),
            ...?widget.cards?.of(state.thread.session?.id),
          ];
          final offset = above.length;
          return LayoutBuilder(
            builder: (context, box) => Stack(
              children: [
                Align(
                  alignment: Alignment.topCenter,
                  child: ListView.builder(
                    controller: _scroll,
                    shrinkWrap: true,
                    reverse: true,
                    padding: EdgeInsets.only(
                      top: WsMetrics.space5,
                      bottom:
                          (widget.input == null ? 0 : inputClearance) +
                          WsMetrics.space1 +
                          _ScrollToEnd.height +
                          WsMetrics.space5,
                    ),
                    itemCount: rows.length + offset,
                    itemBuilder: (context, index) {
                      if (index < offset) {
                        return Center(
                          child: SizedBox(
                            width: readingWidth,
                            child: Padding(
                              padding: const EdgeInsets.only(
                                bottom: WsMetrics.space4,
                              ),
                              child: above[index],
                            ),
                          ),
                        );
                      }
                      final at = rows.length - 1 - (index - offset);
                      final row = rows[at];
                      final item = row.first;
                      final before = at > 0 ? rows[at - 1] : null;
                      final continuesSteer =
                          before != null &&
                          before.length == 1 &&
                          before.first.kind == BridgeItemKind.userMessage &&
                          before.first.steer.value != null &&
                          item.steer.value != null;
                      final fold = folds[item.id];
                      return Center(
                        key: _itemKeys.putIfAbsent(item.id, GlobalKey.new),
                        child: SizedBox(
                          width: readingWidth,
                          child: Padding(
                            padding: const EdgeInsets.only(
                              bottom: WsMetrics.space4,
                            ),
                            child: RepaintBoundary(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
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
                                  if (fold != null && !fold.open)
                                    const SizedBox.shrink()
                                  else if (row.length > 1) ...[
                                    WorkGroup(items: row),
                                    if (extras.lastOfTurn.contains(row.last.id))
                                      AgentTurnLines(
                                        state: state,
                                        turn: row.last.turn,
                                      ),
                                    for (final mention
                                        in extras.mentionsAfter[row.last.id] ??
                                            const [])
                                      MentionBlock(
                                        state: state,
                                        mention: mention,
                                      ),
                                  ] else ...[
                                    if (extras.divider.contains(item.id))
                                      const SinceLastVisit(),
                                    if (item.routine != null)
                                      RoutineHeading(state: state, item: item),
                                    switch (item.marker) {
                                      final text? => MoveMarker(text),
                                      null => switch (item.turnEnd) {
                                        final turn? => GitStatusBuilder(
                                          state: state,
                                          builder: (git) => TurnChanges(
                                            turn: turn,
                                            onOpenDiff:
                                                !git.gitThread ||
                                                    widget.onOpenDiff == null
                                                ? null
                                                : () => widget.onOpenDiff!(
                                                    turn.number,
                                                  ),
                                            onRevert: () => unawaited(
                                              confirmRevert(
                                                context,
                                                state,
                                                turn.number,
                                              ),
                                            ),
                                          ),
                                        ),
                                        null => ItemTile(
                                          item: item,
                                          state: state,
                                          workspace: widget.cards?.workspace,
                                          openCode: widget.openCode,
                                          replyPlace: replies[item.id],
                                          continuesSteer: continuesSteer,
                                        ),
                                      },
                                    },
                                    if (extras.lastOfTurn.contains(item.id))
                                      AgentTurnLines(
                                        state: state,
                                        turn: item.turn,
                                      ),
                                    for (final mention
                                        in extras.mentionsAfter[item.id] ??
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
                  child: _Minimap(
                    prompts: [
                      for (final item in items)
                        if (item.kind == BridgeItemKind.userMessage) item,
                    ],
                    persistent:
                        (box.maxWidth - readingWidth) / 2 >= _minimapGutter,
                    onJump: (prompt) => unawaited(_scrollTo(prompt.turn)),
                  ),
                ),
                Positioned(
                  top: WsMetrics.space4,
                  right: WsMetrics.space5,
                  child: ValueListenableBuilder(
                    valueListenable: widget.finding ?? _never,
                    builder: (context, finding, _) => finding
                        ? DocumentFind(
                            autofocus: true,
                            label: _count,
                            onQuery: _search,
                            onStep: _step,
                            onClose: () => widget.finding!.value = false,
                          )
                        : const SizedBox.shrink(),
                  ),
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}

final _never = ValueNotifier(false);

class _ScrollToEnd extends StatelessWidget {
  const _ScrollToEnd({required this.state, required this.onPressed});

  static const height = 28.0;

  final SessionState state;
  final VoidCallback onPressed;

  String? _waiting() {
    final thread = state.thread;
    final request = thread.request.value ?? thread.secretRequest.value;
    final queued = thread.queued.value.length;
    final parts = [
      if (request != null)
        request.approval != null ? 'Waiting for approval' : 'Waiting for input',
      if (queued > 0) '$queued queued',
    ];
    return parts.isEmpty ? null : parts.join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = TextStyle(color: ws.text, fontSize: WsMetrics.fsCompact);
    return ListenableBuilder(
      listenable: Listenable.merge([
        state.thread.request,
        state.thread.secretRequest,
        state.thread.queued,
      ]),
      builder: (context, _) {
        final waiting = _waiting();
        return Glass(
          child: Material(
            type: MaterialType.transparency,
            child: InkWell(
              key: const Key('scroll to end'),
              onTap: onPressed,
              child: Container(
                height: height,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space4,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: WsMetrics.space2,
                  children: [
                    Icon(
                      LucideIcons.chevronDown,
                      size: 14,
                      color: ws.textMuted,
                    ),
                    Text('Scroll to end', style: style),
                    if (waiting != null)
                      Text(
                        '· $waiting',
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

const _minimapGutter = 48.0;
const _minimapMarkHeight = 2 + WsMetrics.space3;

List<List<ItemView>> _minimapMarks(List<ItemView> prompts, double height) {
  final room = height.isFinite
      ? (height / _minimapMarkHeight).floor()
      : prompts.length;
  final count = math.min(prompts.length, math.max(1, room));
  final marks = List.generate(count, (_) => <ItemView>[]);
  for (var index = 0; index < prompts.length; index++) {
    final mark = (index * (count - 1) / (prompts.length - 1)).round();
    marks[mark].add(prompts[index]);
  }
  return marks;
}

class _Minimap extends StatefulWidget {
  const _Minimap({
    required this.prompts,
    required this.persistent,
    required this.onJump,
  });

  final List<ItemView> prompts;
  final bool persistent;
  final ValueChanged<ItemView> onJump;

  @override
  State<_Minimap> createState() => _MinimapState();
}

class _MinimapState extends State<_Minimap> {
  var _hovered = false;

  Future<void> _open(BuildContext mark, List<ItemView> group) async {
    if (group.length == 1) {
      widget.onJump(group.single);
      return;
    }
    final box = mark.findRenderObject()! as RenderBox;
    final chosen = await showContextMenu<ItemView>(
      context,
      box.localToGlobal(Offset(box.size.width, 0)),
      (choose) => [
        for (final prompt in group)
          MenuRow(label: prompt.text.value, onTap: () => choose(prompt)),
      ],
    );
    if (chosen != null && mounted) widget.onJump(chosen);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (widget.prompts.length < 2) return const SizedBox.shrink();
    return MouseRegion(
      opaque: false,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Opacity(
        opacity: widget.persistent || _hovered ? 1 : 0,
        child: Center(
          child: LayoutBuilder(
            builder: (context, box) => Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final group in _minimapMarks(
                  widget.prompts,
                  box.maxHeight,
                ))
                  Tooltip(
                    message: group.first.text.value,
                    child: Builder(
                      builder: (mark) => InkWell(
                        onTap: () => unawaited(_open(mark, group)),
                        child: SizedBox(
                          width: WsMetrics.space7,
                          height: _minimapMarkHeight,
                          child: Center(
                            child: Container(
                              key: const Key('minimap mark'),
                              width: WsMetrics.space4,
                              height: 2,
                              color: ws.textFaint,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

List<List<ItemView>> _rows(List<ItemView> items, AgentExtras extras) {
  bool plain(ItemView item) =>
      (_isToolCall(item) || item.kind == BridgeItemKind.reasoning) &&
      item.marker == null &&
      item.turnEnd == null &&
      item.routine == null &&
      !extras.divider.contains(item.id);
  bool endsWithExtras(ItemView item) =>
      extras.lastOfTurn.contains(item.id) ||
      (extras.mentionsAfter[item.id]?.isNotEmpty ?? false);
  final rows = <List<ItemView>>[];
  for (final item in items) {
    if (rows.isNotEmpty &&
        plain(item) &&
        plain(rows.last.last) &&
        !endsWithExtras(rows.last.last)) {
      rows.last.add(item);
    } else {
      rows.add([item]);
    }
  }
  return rows;
}

typedef _Fold = ({String label, bool open});

({List<List<ItemView>> rows, Map<int, _Fold> folds}) _folded(
  List<List<ItemView>> rows,
  AgentExtras extras,
  List<BridgeTurn> turns,
  Set<int> unfolded,
) {
  final finished = {
    for (final turn in turns)
      if (turn.status == BridgeTurnStatus.completed ||
          turn.status == BridgeTurnStatus.aborted)
        turn.number.toInt(): turn,
  };
  final lastReply = <int, int>{
    for (final row in rows)
      for (final item in row)
        if (item.kind == BridgeItemKind.assistantMessage &&
            item.turnEnd == null)
          item.turn: item.id,
  };
  bool work(ItemView item) =>
      _isToolCall(item) || item.kind == BridgeItemKind.reasoning;
  bool hidden(List<ItemView> row) {
    final item = row.first;
    final last = row.last;
    return finished.containsKey(item.turn) &&
        item.marker == null &&
        item.turnEnd == null &&
        item.routine == null &&
        !extras.divider.contains(item.id) &&
        !extras.lastOfTurn.contains(last.id) &&
        (extras.mentionsAfter[last.id]?.isEmpty ?? true) &&
        (work(item) ||
            (item.kind == BridgeItemKind.assistantMessage &&
                lastReply[item.turn] != item.id));
  }

  final working = {
    for (final row in rows)
      if (hidden(row) && row.any(work)) row.first.turn,
  };
  final folds = <int, _Fold>{};
  final kept = <List<ItemView>>[];
  final started = <int>{};
  for (final row in rows) {
    final turn = row.first.turn;
    if (!working.contains(turn) || !hidden(row)) {
      kept.add(row);
    } else if (started.add(turn)) {
      folds[row.first.id] = (
        label: _foldLabel(finished[turn]!),
        open: unfolded.contains(turn),
      );
      kept.add(row);
    } else if (unfolded.contains(turn)) {
      kept.add(row);
    }
  }
  return (rows: kept, folds: folds);
}

String _foldLabel(BridgeTurn turn) {
  final started = turn.startedMs;
  final ended = turn.endedMs;
  final elapsed = started == null || ended == null
      ? null
      : formatElapsed((ended - started).toInt());
  return switch ((turn.status == BridgeTurnStatus.aborted, elapsed)) {
    (true, null) => 'You stopped this response',
    (true, final time?) => 'You stopped after $time',
    (false, null) => 'Worked',
    (false, final time?) => 'Worked for $time',
  };
}

class TurnFold extends StatelessWidget {
  const TurnFold({
    super.key,
    required this.label,
    required this.open,
    required this.onToggle,
  });

  final String label;
  final bool open;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.only(bottom: WsMetrics.space2),
      padding: const EdgeInsets.only(
        top: WsMetrics.space1,
        bottom: WsMetrics.space2,
      ),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      alignment: Alignment.centerLeft,
      child: Semantics(
        button: true,
        expanded: open,
        child: InkWell(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          onTap: onToggle,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: WsMetrics.space1,
              children: [
                Text(
                  label,
                  style: TextStyle(
                    color: ws.textMuted,
                    fontSize: WsMetrics.fsCompact,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
                Icon(
                  open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: 14,
                  color: ws.textMuted,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

List<ItemView> _shown(List<ItemView> items, ToolCallVisibility visibility) =>
    switch (visibility) {
      ToolCallVisibility.showAll => items,
      ToolCallVisibility.hideSuccessful => [
        for (final item in items)
          if (!(_isToolCall(item) && _succeeded(item))) item,
      ],
      ToolCallVisibility.hideAll => [
        for (final item in items)
          if (!_isToolCall(item)) item,
      ],
      ToolCallVisibility.zen => [
        for (final item in items)
          if (!_isToolCall(item) && item.kind != BridgeItemKind.reasoning) item,
      ],
    };

bool _succeeded(ItemView item) {
  final outcome = item.outcome.value;
  return outcome != null && !outcome.failed && !outcome.stopped;
}

bool _isToolCall(ItemView item) =>
    item.opening == BridgeOpening.none &&
    item.render.value == null &&
    item.sent.value == null &&
    switch (item.kind) {
      BridgeItemKind.userMessage ||
      BridgeItemKind.assistantMessage ||
      BridgeItemKind.reasoning ||
      BridgeItemKind.approvalRequest ||
      BridgeItemKind.error ||
      BridgeItemKind.systemNotice ||
      BridgeItemKind.taskList ||
      BridgeItemKind.proposedPlan => false,
      _ => true,
    };

class WorkGroup extends StatefulWidget {
  const WorkGroup({super.key, required this.items});

  final List<ItemView> items;

  @override
  State<WorkGroup> createState() => _WorkGroupState();
}

class _WorkGroupState extends State<WorkGroup> {
  static const _areaHeight = 288.0;

  var _open = false;

  final _area = ScrollController();

  @override
  void didUpdateWidget(WorkGroup old) {
    super.didUpdateWidget(old);
    if (widget.items.length <= old.items.length || !_area.hasClients) return;
    final position = _area.position;
    if (position.maxScrollExtent - position.pixels > 1) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_area.hasClients) _area.jumpTo(_area.position.maxScrollExtent);
    });
  }

  @override
  void dispose() {
    _area.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    final tools = [
      for (final item in widget.items)
        if (item.kind != BridgeItemKind.reasoning) item,
    ];
    final thoughts = [
      for (final item in widget.items)
        if (item.kind == BridgeItemKind.reasoning) item,
    ];
    return ListenableBuilder(
      listenable: Listenable.merge([
        for (final item in widget.items) item.outcome,
        for (final thought in thoughts) thought.text,
      ]),
      builder: (context, _) {
        final running = tools
            .where((item) => item.outcome.value == null)
            .length;
        final latest = thoughts
            .map((thought) => thought.text.value)
            .where((text) => text.trim().isNotEmpty)
            .lastOrNull;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            InkWell(
              key: const Key('tool group'),
              borderRadius: BorderRadius.circular(WsMetrics.radius),
              onTap: () => setState(() => _open = !_open),
              child: SizedBox(
                height: _rowHeight,
                child: Row(
                  children: [
                    SizedBox(
                      width: WsMetrics.iconMd,
                      child: Icon(
                        _open
                            ? LucideIcons.chevronDown
                            : LucideIcons.chevronRight,
                        size: 12,
                        color: ws.textFaint,
                      ),
                    ),
                    const SizedBox(width: WsMetrics.space3),
                    Text('${tools.length} tool calls', style: style),
                    if (running > 0) ...[
                      const SizedBox(width: WsMetrics.space3),
                      Text('$running running', style: style),
                    ],
                  ],
                ),
              ),
            ),
            if (!_open && latest != null) ReasoningRow(text: latest),
            if (_open)
              Semantics(
                label: 'Tool calls',
                container: true,
                child: ConstrainedBox(
                  constraints: BoxConstraints(
                    maxHeight: math.min(
                      _areaHeight,
                      MediaQuery.sizeOf(context).height / 2,
                    ),
                  ),
                  child: ListView.builder(
                    controller: _area,
                    shrinkWrap: true,
                    padding: EdgeInsets.zero,
                    itemCount: widget.items.length,
                    itemBuilder: (context, index) {
                      final item = widget.items[index];
                      return Padding(
                        padding: const EdgeInsets.only(top: WsMetrics.space2),
                        child: item.kind == BridgeItemKind.reasoning
                            ? ReasoningRow(item: item)
                            : ToolRow(item: item),
                      );
                    },
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class TurnChanges extends StatelessWidget {
  const TurnChanges({
    super.key,
    required this.turn,
    this.onOpenDiff,
    this.onRevert,
  });

  final BridgeTurn turn;
  final VoidCallback? onOpenDiff;

  final VoidCallback? onRevert;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final files = turn.files;
    final style = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    return Row(
      children: [
        Text('$files changed file${files == 1 ? '' : 's'}', style: style),
        const SizedBox(width: WsMetrics.space4),
        Text('+${turn.added}', style: style.copyWith(color: ws.success)),
        const SizedBox(width: WsMetrics.space2),
        Text('−${turn.removed}', style: style.copyWith(color: ws.danger)),
        if (onOpenDiff case final open?) ...[
          const SizedBox(width: WsMetrics.space3),
          GhostButton(label: 'Open diff', onPressed: open),
        ],
        if (onRevert case final revert?) ...[
          const SizedBox(width: WsMetrics.space1),
          Flexible(
            child: GhostButton(
              label: 'Revert files to before this turn…',
              icon: LucideIcons.undo2,
              onPressed: revert,
            ),
          ),
        ],
      ],
    );
  }
}

class ApprovalRow extends StatelessWidget {
  const ApprovalRow({
    super.key,
    required this.state,
    required this.request,
    required this.approval,
  });

  final SessionState state;
  final BridgeRequest request;
  final BridgeApproval approval;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final options = approval.options.isEmpty
        ? _defaultOptions
        : approval.options;
    final primary = [
      for (final option in options)
        if (option.decision == 'decline' || option.decision == 'accept') option,
    ];
    final more = [
      for (final option in options)
        if (option.decision != 'decline' && option.decision != 'accept') option,
    ];
    void answer(BridgeApprovalOption option) =>
        unawaited(state.thread.respond(request, option.decision));
    final small = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Text(
            _approvalTitle(approval.kind),
            style: Theme.of(context).textTheme.labelMedium,
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 160),
            child: SingleChildScrollView(
              child: SelectableText(approval.prompt, style: monoStyle(context)),
            ),
          ),
          if (approval.reason case final reason?) Text(reason, style: small),
          Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(LucideIcons.shield, size: 12, color: ws.warning),
              Text(
                'Waiting for approval',
                style: TextStyle(
                  color: ws.warning,
                  fontSize: WsMetrics.fsCompact,
                ),
              ),
              const Spacer(),
              for (final option in primary) _answerButton(option, answer),
              if (more.isNotEmpty)
                MenuButton<BridgeApprovalOption>(
                  tooltip: 'More approval options',
                  onSelected: answer,
                  entries: (choose) => [
                    for (final option in more)
                      MenuRow(label: option.label, onTap: () => choose(option)),
                  ],
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    child: Text('More', style: small),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _answerButton(
    BridgeApprovalOption option,
    void Function(BridgeApprovalOption) answer,
  ) {
    final button = option.decision == 'accept'
        ? PrimaryButton(label: option.label, onPressed: () => answer(option))
        : SecondaryButton(label: option.label, onPressed: () => answer(option));
    final warning = option.warning;
    return warning == null ? button : Tooltip(message: warning, child: button);
  }
}

const _defaultOptions = [
  BridgeApprovalOption(decision: 'cancel', label: 'Cancel'),
  BridgeApprovalOption(decision: 'decline', label: 'Decline'),
  BridgeApprovalOption(
    decision: 'acceptForSession',
    label: 'Always allow this thread',
  ),
  BridgeApprovalOption(decision: 'accept', label: 'Approve'),
];

String _approvalTitle(String kind) => switch (kind) {
  'command' => 'Command approval',
  'file_change' || 'file-change' => 'File change approval',
  'file_read' || 'file-read' => 'File read approval',
  'permission' => 'App permission approval',
  'mcp-elicitation' => 'App access approval',
  _ => 'Approval',
};

class ItemTile extends StatelessWidget {
  const ItemTile({
    super.key,
    required this.item,
    required this.state,
    this.workspace,
    this.openCode,
    this.replyPlace,
    this.continuesSteer = false,
  });

  final ItemView item;
  final SessionState state;
  final WorkspaceState? workspace;
  final ValueChanged<String>? openCode;
  final ({bool last, bool alwaysVisible})? replyPlace;
  final bool continuesSteer;

  static HtmlRenderView renderView = webKitHtmlRenderView;

  void _cite(String selected) {
    final thread = state.thread.session?.id;
    final environment = state.environmentOf(state.thread.address);
    final message = item.messageId;
    if (thread == null || environment == null) return;
    final cite = message == null
        ? null
        : citationOf(
            environmentId: environment,
            threadId: thread,
            messageId: message,
            source: chatMarkdownPlainText(item.text.value),
            selected: selected,
          );
    if (cite == null) {
      state.notify(NoticeLevel.info, 'That selection cannot be cited.');
      return;
    }
    state.addCitation(cite);
  }

  Widget _sentText(String text, TextStyle? prose) {
    final split = splitAssistantCitations(text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space2,
      children: [
        for (final cite in split.citations)
          CitationChip(
            cite,
            onOpen: () => unawaited(
              state.openSource(cite.threadId, environment: cite.environmentId),
            ),
          ),
        if (split.body.isNotEmpty)
          SentText(
            split.body,
            style: prose,
            openPage: _openPage,
            openCode: openCode,
          ),
      ],
    );
  }

  void Function(String page)? get _openPage {
    final workspace = this.workspace;
    if (workspace == null) return null;
    return (page) {
      if (!workspace.openPageById(page)) {
        workspace.report('This Page is no longer in the Workspace.');
      }
    };
  }

  Widget _markdown(String text, {ValueChanged<String>? onCite}) {
    final workspace = this.workspace;
    return MarkdownView(
      text: text,
      chat: true,
      onCite: onCite,
      embed: workspace == null
          ? null
          : (page, block, link) => AppEmbed(
              state: workspace,
              page: page,
              block: block,
              link: link,
            ),
      openPage: _openPage,
      openCode: openCode,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final prose = Theme.of(context).textTheme.bodyLarge;
    return ListenableBuilder(
      listenable: Listenable.merge([
        item.text,
        item.outcome,
        item.render,
        item.sent,
        item.steer,
      ]),
      builder: (context, _) {
        final text = item.text.value;
        if (item.sent.value case final sent?) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: WsMetrics.space1,
            children: [
              Text(
                'T3 Code',
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.textMuted,
                ),
              ),
              _markdown(sent),
            ],
          );
        }
        if (item.render.value case final render?) {
          return HtmlRenderRow(
            key: ValueKey(render.attachmentId),
            render: render,
            load: () async {
              final session = state.thread.session;
              if (session == null) throw StateError('No thread is open.');
              return session.htmlRenderPage(render.attachmentId, render.title);
            },
            view: renderView,
          );
        }
        if (item.opening != BridgeOpening.none && text.isEmpty) {
          return OpeningLine(state: state, item: item);
        }
        return switch (item.kind) {
          BridgeItemKind.userMessage => _HoverActions(
            end: true,
            message: Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                if (!continuesSteer)
                  if (item.steer.value case final steer?) _SteerMarker(steer),
                Align(
                  alignment: Alignment.centerRight,
                  child: Container(
                    constraints: const BoxConstraints(
                      maxWidth: readingWidth * 0.8,
                    ),
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space5,
                      vertical: WsMetrics.space4,
                    ),
                    decoration: BoxDecoration(
                      color: ws.hover,
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
                    ),
                    child: _sentText(text, prose),
                  ),
                ),
              ],
            ),
            actions: [
              GhostButton(
                label: 'Edit from here',
                onPressed: () =>
                    unawaited(confirmRevert(context, state, item.turn)),
              ),
              GhostButton(
                label: 'Copy message',
                onPressed: () =>
                    unawaited(Clipboard.setData(ClipboardData(text: text))),
              ),
            ],
          ),
          BridgeItemKind.assistantMessage => switch (replyPlace) {
            null => _markdown(text, onCite: _cite),
            final place => _HoverActions(
              end: false,
              alwaysVisible: place.alwaysVisible,
              message: _markdown(text, onCite: _cite),
              actions: [
                LiquidIconButton(
                  icon: LucideIcons.copy,
                  tooltip: 'Copy message',
                  onPressed: () =>
                      unawaited(Clipboard.setData(ClipboardData(text: text))),
                ),
                if (item.outcome.value != null) ...[
                  LiquidIconButton(
                    icon: LucideIcons.reply,
                    tooltip: 'Reply to this response',
                    onPressed: () =>
                        state.composerDrafts.replace(_quoted(text)),
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.gitFork,
                    tooltip: 'Fork from this response',
                    onPressed: () => unawaited(state.thread.fork(item.turn)),
                  ),
                ],
                if (place.last)
                  if (_endedAt(state, item.turn) case final ended?)
                    Text(
                      formatClockMs(ended),
                      style: TextStyle(
                        color: ws.textMuted,
                        fontSize: WsMetrics.fsSmall,
                      ),
                    ),
              ],
            ),
          },
          BridgeItemKind.reasoning => ReasoningRow(item: item),
          BridgeItemKind.approvalRequest => ValueListenableBuilder(
            valueListenable: state.thread.requests,
            builder: (context, requests, _) {
              final request = requests
                  .where((request) => request.id == item.requestId)
                  .firstOrNull;
              final approval = request?.approval;
              return approval != null
                  ? ApprovalRow(
                      state: state,
                      request: request!,
                      approval: approval,
                    )
                  : const SizedBox.shrink();
            },
          ),
          BridgeItemKind.systemNotice => WarningNotice(
            text,
            info: !item.warning,
          ),
          BridgeItemKind.error => _ErrorRow(text: text),
          BridgeItemKind.taskList => TaskListRow(item: item, state: state),
          BridgeItemKind.proposedPlan => PlanCard(text: text),
          _ => ToolRow(item: item),
        };
      },
    );
  }
}

const _rowHeight = 28.0;

List<InlineSpan> _inlineMarkdown(String text, TextStyle base, WsPalette ws) {
  final spans = <InlineSpan>[];
  for (final block in ChatMarkdown.read(text)) {
    final runs = block.kind == BridgePastedKind.paragraph
        ? [
            for (final run in block.paragraph.runs)
              (run.text, {for (final mark in run.marks) mark.kind: mark}),
          ]
        : [(block.text, const <BridgeMarkKind, BridgeMark>{})];
    var first = true;
    for (final (text, marks) in runs) {
      final flat = text.replaceAll(RegExp(r'\s+'), ' ');
      if (flat.trim().isEmpty) continue;
      spans.add(
        TextSpan(
          text: first && spans.isNotEmpty ? ' ${flat.trimLeft()}' : flat,
          style: markedStyle(base, marks, ws),
        ),
      );
      first = false;
    }
  }
  return spans;
}

class ReasoningRow extends StatefulWidget {
  const ReasoningRow({super.key, this.item, this.text});

  final ItemView? item;

  final String? text;

  @override
  State<ReasoningRow> createState() => _ReasoningRowState();
}

class _ReasoningRowState extends State<ReasoningRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    Widget row(Widget label) => SizedBox(
      height: _rowHeight,
      child: Row(
        children: [
          Icon(LucideIcons.brain, size: WsMetrics.iconMd, color: ws.textMuted),
          const SizedBox(width: WsMetrics.space3),
          Expanded(child: label),
        ],
      ),
    );
    Widget summary(String text) => Text.rich(
      TextSpan(children: _inlineMarkdown(text, muted, ws)),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
    );
    final thought = widget.item;
    if (thought == null) return row(summary(widget.text ?? ''));
    return ValueListenableBuilder(
      valueListenable: thought.text,
      builder: (context, value, _) {
        if (value.trim().isEmpty) return const SizedBox.shrink();
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            InkWell(
              borderRadius: BorderRadius.circular(WsMetrics.radius),
              onTap: () => setState(() => _open = !_open),
              child: row(
                _open ? Text('Thought', style: muted) : summary(value),
              ),
            ),
            if (_open)
              Padding(
                padding: const EdgeInsets.only(
                  left: WsMetrics.iconMd + WsMetrics.space3,
                  bottom: WsMetrics.space2,
                ),
                child: MarkdownView(text: value, chat: true),
              ),
          ],
        );
      },
    );
  }
}

class WorkingRow extends StatefulWidget {
  const WorkingRow({super.key, this.startedMs, this.awaiting});

  final int? startedMs;

  final String? awaiting;

  @override
  State<WorkingRow> createState() => _WorkingRowState();
}

class _WorkingRowState extends State<WorkingRow> {
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    _tick = Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final started = widget.startedMs;
    final seconds = started == null
        ? null
        : math.max(
            0,
            (DateTime.now().millisecondsSinceEpoch - started) ~/ 1000,
          );
    final time = switch (seconds) {
      null => null,
      < 60 => '${seconds}s',
      _ => formatDuration(seconds * 1000),
    };
    return Text(
      widget.awaiting ?? (time == null ? 'Working...' : 'Working for $time'),
      style: TextStyle(
        color: context.ws.textMuted,
        fontSize: WsMetrics.fsCompact,
      ),
    );
  }
}

class _SteerMarker extends StatelessWidget {
  const _SteerMarker(this.steer);

  final BridgeSteer steer;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final waiting = steer.waiting;
    return Tooltip(
      message: waiting
          ? 'Waiting for the agent to read this. It reads steers between steps, after a running command finishes.'
          : steer.promoted
          ? 'Originally queued, then promoted to steer the active turn'
          : 'Steered the active turn',
      child: Padding(
        padding: const EdgeInsets.only(bottom: WsMetrics.space1),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Icon(LucideIcons.redo2, size: 12, color: ws.textMuted),
            Text(
              waiting ? 'Steer · waiting to be read' : 'Steer',
              style: TextStyle(
                color: ws.textMuted,
                fontSize: WsMetrics.fsSmall,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

String _quoted(String text) =>
    '${text.trimRight().split('\n').map((line) => line.isEmpty ? '>' : '> $line').join('\n')}\n\n';

Map<int, ({bool last, bool alwaysVisible})> _replyPlaces(
  List<ItemView> items,
  Set<int> running,
) {
  final found = <int, ({bool last, bool alwaysVisible})>{};
  final after = <int, ({bool reply, bool tools})>{};
  for (final item in items.reversed) {
    final tail = after[item.turn] ?? (reply: false, tools: false);
    final reply =
        item.kind == BridgeItemKind.assistantMessage && item.turnEnd == null;
    if (reply && !running.contains(item.turn)) {
      found[item.id] = (
        last: !tail.reply,
        alwaysVisible: !tail.reply && tail.tools,
      );
    }
    after[item.turn] = (
      reply: tail.reply || reply,
      tools: tail.tools || _isToolCall(item),
    );
  }
  return found;
}

int? _endedAt(SessionState state, int turn) => state.thread.turns.value
    .where((item) => item.number.toInt() == turn)
    .firstOrNull
    ?.endedMs
    ?.toInt();

class _HoverActions extends StatefulWidget {
  const _HoverActions({
    required this.end,
    required this.message,
    required this.actions,
    this.alwaysVisible = false,
  });

  final bool end;
  final Widget message;
  final List<Widget> actions;
  final bool alwaysVisible;

  @override
  State<_HoverActions> createState() => _HoverActionsState();
}

class _HoverActionsState extends State<_HoverActions> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: Column(
      crossAxisAlignment: widget.end
          ? CrossAxisAlignment.end
          : CrossAxisAlignment.start,
      children: [
        widget.message,
        Opacity(
          opacity: _hovered || widget.alwaysVisible ? 1 : 0,
          child: IgnorePointer(
            ignoring: !_hovered && !widget.alwaysVisible,
            child: Wrap(
              alignment: widget.end ? WrapAlignment.end : WrapAlignment.start,
              children: widget.actions,
            ),
          ),
        ),
      ],
    ),
  );
}

class _ErrorRow extends StatelessWidget {
  const _ErrorRow({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) =>
      WarningNotice(_errorMessage(text), danger: true);

  static String _errorMessage(String text) {
    try {
      if (jsonDecode(text) case {'error': {'message': final String message}}
          when message.trim().isNotEmpty) {
        return message;
      }
    } on FormatException catch (_) {}
    return text;
  }
}

class ToolRow extends StatefulWidget {
  const ToolRow({super.key, required this.item});

  final ItemView item;

  @override
  State<ToolRow> createState() => _ToolRowState();
}

class _ToolRowState extends State<ToolRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final item = widget.item;
    final target = item.target ?? '';
    return ValueListenableBuilder(
      valueListenable: item.outcome,
      builder: (context, outcome, _) {
        final (mark, markColor) = switch (outcome) {
          (stopped: true, failed: _, durationMs: _) => (
            LucideIcons.circleSlash,
            ws.textMuted,
          ),
          (failed: true, stopped: _, durationMs: _) => (
            LucideIcons.x,
            ws.danger,
          ),
          (failed: false, stopped: _, durationMs: _) => (
            LucideIcons.check,
            ws.success,
          ),
          null => (LucideIcons.loader, ws.textFaint),
        };
        final duration = outcome?.durationMs;
        final muted = TextStyle(
          color: ws.textMuted,
          fontSize: WsMetrics.fsSmall,
        );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              button: true,
              expanded: _open,
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                onTap: () => setState(() => _open = !_open),
                child: SizedBox(
                  height: _rowHeight,
                  child: Row(
                    children: [
                      SizedBox(
                        width: WsMetrics.iconMd,
                        child: Icon(mark, size: 14, color: markColor),
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(
                        child: Text.rich(
                          TextSpan(
                            children: [
                              TextSpan(
                                text: outcome?.stopped == true
                                    ? 'Stopped'
                                    : item.tool ?? '',
                                style: TextStyle(
                                  color: ws.textMuted,
                                  fontSize: WsMetrics.fsCompact,
                                ),
                              ),
                              const WidgetSpan(
                                child: SizedBox(width: WsMetrics.space3),
                              ),
                              TextSpan(text: target, style: monoStyle(context)),
                            ],
                          ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      if (duration != null)
                        Text(formatDuration(duration), style: muted),
                    ],
                  ),
                ),
              ),
            ),
            if (_open)
              Padding(
                padding: const EdgeInsets.only(
                  left: WsMetrics.iconMd + WsMetrics.space3,
                  top: WsMetrics.space1,
                  bottom: WsMetrics.space3,
                ),
                child: ValueListenableBuilder(
                  valueListenable: item.text,
                  builder: (context, output, _) => Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: WsMetrics.space2,
                    children: [
                      if (target.isNotEmpty)
                        Text(
                          item.kind == BridgeItemKind.commandExecution
                              ? '\$ $target'
                              : target,
                          style: monoStyle(context),
                        ),
                      if (output.trim().isNotEmpty)
                        Text(
                          output.trimRight(),
                          style: monoStyle(context, color: ws.textMuted),
                        )
                      else if (outcome != null)
                        Text(
                          'No output.',
                          style: muted.copyWith(fontStyle: FontStyle.italic),
                        ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class MoveMarker extends StatelessWidget {
  const MoveMarker(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final rule = Expanded(child: Divider(height: 1, color: ws.border));
    return Row(
      children: [
        rule,
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          child: Text(
            text,
            style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
          ),
        ),
        rule,
      ],
    );
  }
}
