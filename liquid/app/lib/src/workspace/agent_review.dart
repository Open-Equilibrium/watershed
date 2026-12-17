import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'history_dialog.dart' show agentName, whenOf;
import 'workspace_state.dart';

class PageReview extends ChangeNotifier {
  PageReview(this.state, this.page, this.agents) {
    state.reviews.addListener(_changed);
    unawaited(_read());
  }

  final WorkspaceState state;
  final String page;
  List<HostAgent> agents;
  BridgeReviewMarks marks = const BridgeReviewMarks(created: null, marks: []);
  String? _shown;
  int _at = 0;
  int _reads = 0;
  bool _disposed = false;

  List<BridgePending> get steps => [
    for (final pending in state.reviews.value)
      if (pending.pages.contains(page) && pending.action != marks.created)
        pending,
  ];

  BridgePending? get created => state.reviews.value
      .where((pending) => pending.action == marks.created)
      .firstOrNull;

  int get current {
    final steps = this.steps;
    if (steps.isEmpty) return 0;
    final found = steps.indexWhere((step) => step.action == _shown);
    return found >= 0 ? found : _at.clamp(0, steps.length - 1);
  }

  BridgePending? get shown => steps.elementAtOrNull(current);

  void step(int by) {
    final steps = this.steps;
    if (steps.isEmpty) return;
    _at = (current + by) % steps.length;
    _shown = steps[_at].action;
    notifyListeners();
  }

  void _changed() => unawaited(_read());

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final found = await state.workspace.reviewMarks(page: page);
      if (_disposed || read != _reads) return;
      marks = found;
      notifyListeners();
    } on Object catch (error) {
      if (!_disposed) state.readFailed(error);
    }
  }

  BridgePending? _pending(String action) => state.reviews.value
      .where((pending) => pending.action == action)
      .firstOrNull;

  BridgeReviewMark? _find(
    BridgeReviewMarkKind kind,
    String block, {
    String? row,
    String? field,
  }) => marks.marks
      .where(
        (mark) =>
            mark.kind == kind &&
            mark.block == block &&
            mark.row == row &&
            mark.field == field &&
            _pending(mark.action) != null,
      )
      .firstOrNull;

  BridgeReviewMark? block(String block) =>
      _find(BridgeReviewMarkKind.block, block);

  BridgeReviewMark? row(String table, String row) =>
      _find(BridgeReviewMarkKind.row, table, row: row);

  BridgeReviewMark? cell(String table, String row, String field) =>
      _find(BridgeReviewMarkKind.cell, table, row: row, field: field);

  List<BridgeReviewMark> removed(String table) => [
    for (final mark in marks.marks)
      if (mark.kind == BridgeReviewMarkKind.removed &&
          mark.block == table &&
          _pending(mark.action) != null)
        mark,
  ];

  String nameOf(BridgeActor actor) => agentName(state, actor, agents);

  String byOf(String action) => switch (_pending(action)) {
    final pending? => nameOf(pending.actor),
    null => 'An agent',
  };

  String describe(BridgeReviewMark mark, String what) {
    final pending = _pending(mark.action);
    final at = pending == null ? '' : ' · ${whenOf(pending.at)}';
    return '$what by ${byOf(mark.action)}$at';
  }

  bool isShown(BridgeReviewMark mark) => shown?.action == mark.action;

  List<int> numbersAt(String block) {
    final steps = this.steps;
    return {
      for (final mark in marks.marks)
        if (mark.block == block)
          if (steps.indexWhere((step) => step.action == mark.action)
              case final index when index >= 0)
            index + 1,
    }.toList()..sort();
  }

  @override
  void dispose() {
    _disposed = true;
    state.reviews.removeListener(_changed);
    super.dispose();
  }
}

class ReviewScope extends InheritedNotifier<PageReview> {
  const ReviewScope({
    super.key,
    required PageReview review,
    required super.child,
  }) : super(notifier: review);

  static PageReview? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ReviewScope>()?.notifier;
}

Widget reviewedCell(
  BuildContext context,
  String table,
  String row,
  String field,
  Widget child,
) {
  final review = ReviewScope.of(context);
  if (review == null) return child;
  final cell = review.cell(table, row, field);
  final added = cell == null ? review.row(table, row) : null;
  final mark = cell ?? added;
  if (mark == null) return child;
  final ws = context.ws;
  return Tooltip(
    key: ValueKey('review cell $row $field'),
    message: review.describe(mark, cell != null ? 'Changed' : 'Added'),
    child: DecoratedBox(
      decoration: BoxDecoration(
        color: ws.tideUnder,
        border: Border(bottom: BorderSide(color: ws.tide, width: 2)),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 1),
        child: child,
      ),
    ),
  );
}

class ReviewRemoved extends StatelessWidget {
  const ReviewRemoved({super.key, required this.table});

  final String table;

  @override
  Widget build(BuildContext context) {
    final review = ReviewScope.of(context);
    final removed = review?.removed(table) ?? const [];
    if (review == null || removed.isEmpty) return const SizedBox.shrink();
    final ws = context.ws;
    final by = {for (final mark in removed) review.byOf(mark.action)};
    final count = removed.length;
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: Tooltip(
        message: [for (final mark in removed) review.describe(mark, 'Removed')]
            .join('\n'),
        child: Container(
          key: ValueKey('review removed $table'),
          margin: const EdgeInsets.only(top: WsMetrics.space2),
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
          decoration: BoxDecoration(
            color: ws.recess,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            border: Border.all(color: ws.border),
          ),
          child: Text(
            '$count ${count == 1 ? 'row' : 'rows'} removed by '
            '${by.length == 1 ? by.single : 'agents'}',
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              color: ws.textMuted,
            ),
          ),
        ),
      ),
    );
  }
}

class ReviewMarked extends StatelessWidget {
  const ReviewMarked({super.key, required this.block, required this.child});

  final String block;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final review = ReviewScope.of(context);
    if (review == null) return child;
    final numbers = review.numbersAt(block);
    final mark = review.block(block);
    final ws = context.ws;
    final current = review.current + 1;
    final shown = Column(
      children: [
        for (final number in numbers)
          SizedBox(
            key: ValueKey('review number $number'),
            width: 20,
            child: Text(
              '$number',
              textAlign: TextAlign.center,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                height: WsMetrics.lhCompact / WsMetrics.fsCompact,
                fontWeight: number == current
                    ? FontWeight.w800
                    : WsMetrics.fwSemibold,
                color: ws.tide,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
      ],
    );
    return Stack(
      clipBehavior: Clip.none,
      children: [
        child,
        if (numbers.isNotEmpty)
          PositionedDirectional(
            start: -_numberGutter,
            top: 2,
            child: mark == null
                ? shown
                : Tooltip(
                    key: ValueKey('review mark $block'),
                    message: review.describe(mark, 'Changed'),
                    child: shown,
                  ),
          ),
      ],
    );
  }
}

const double _numberGutter = 30;

class ReviewBanner extends StatelessWidget {
  const ReviewBanner({super.key, required this.review});

  final PageReview review;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: review,
    builder: (context, _) {
      final created = review.created;
      if (created == null) return const SizedBox.shrink();
      final ws = context.ws;
      return Container(
        key: const Key('review banner'),
        color: ws.tideUnder,
        padding: const EdgeInsetsDirectional.only(
          start: WsMetrics.space6,
          end: 10,
          top: WsMetrics.space2,
          bottom: WsMetrics.space2,
        ),
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Expanded(
              child: Text.rich(
                TextSpan(
                  children: [
                    TextSpan(
                      text: review.nameOf(created.actor),
                      style: TextStyle(
                        color: ws.tide,
                        fontWeight: WsMetrics.fwSemibold,
                      ),
                    ),
                    TextSpan(
                      text: ' created this Page · ${whenOf(created.at)}',
                    ),
                  ],
                ),
                style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
              ),
            ),
            SecondaryButton(
              key: const Key('review banner revert'),
              label: 'Revert',
              onPressed: () =>
                  unawaited(review.state.revertChanges([created.action])),
            ),
            PrimaryButton(
              key: const Key('review banner keep'),
              label: 'Keep',
              onPressed: () => unawaited(review.state.keep([created.action])),
            ),
          ],
        ),
      );
    },
  );
}

class ReviewBar extends StatelessWidget {
  const ReviewBar({super.key, required this.review});

  final PageReview review;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([review, review.state.reviews]),
    builder: (context, _) {
      final steps = review.steps;
      final shown = review.shown;
      if (shown == null) return const SizedBox.shrink();
      final ws = context.ws;
      final names = {for (final step in steps) review.nameOf(step.actor)};
      final count = steps.length;
      final changes = '$count ${count == 1 ? 'change' : 'changes'}';
      final actions = [for (final step in steps) step.action];
      return FloatingPanel(
        key: const Key('review bar'),
        padding: const EdgeInsets.fromLTRB(
          WsMetrics.space4,
          WsMetrics.space1,
          WsMetrics.space1,
          WsMetrics.space1,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            Text(
              names.length == 1
                  ? '${names.single} · $changes'
                  : 'Agents · $changes',
            ),
            LiquidIconButton(
              key: const Key('review previous'),
              icon: LucideIcons.arrowUp,
              tooltip: 'Previous change',
              onPressed: count > 1 ? () => review.step(-1) : null,
              disabledReason: 'This is the only change',
            ),
            Text(
              '${review.current + 1} of $count',
              style: TextStyle(color: ws.textMuted),
            ),
            LiquidIconButton(
              key: const Key('review next'),
              icon: LucideIcons.arrowDown,
              tooltip: 'Next change',
              onPressed: count > 1 ? () => review.step(1) : null,
              disabledReason: 'This is the only change',
            ),
            Flexible(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 280),
                child: Text(
                  shown.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: ws.textMuted),
                ),
              ),
            ),
            SecondaryButton(
              key: const Key('review revert'),
              label: 'Revert',
              onPressed: () =>
                  unawaited(review.state.revertChanges([shown.action])),
            ),
            PrimaryButton(
              key: const Key('review keep'),
              label: 'Keep',
              onPressed: () => unawaited(review.state.keep([shown.action])),
            ),
            SizedBox(height: 20, child: VerticalDivider(color: ws.border)),
            GhostButton(
              label: 'Keep all',
              onPressed: () => unawaited(review.state.keep(actions)),
            ),
          ],
        ),
      );
    },
  );
}
