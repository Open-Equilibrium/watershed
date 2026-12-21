import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderStack;

import '../controls.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/glass.dart' show GlassRim;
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
      if (shows(pending) && pending.action != marks.created) pending,
  ];

  @protected
  bool shows(BridgePending pending) => pending.pages.contains(page);

  @protected
  Future<BridgeReviewMarks> readMarks() =>
      state.workspace.reviewMarks(page: page);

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
      final found = await readMarks();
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

  final link = LayerLink();
  final target = ValueNotifier<BuildContext?>(null);
  String? _anchorView;

  String? get anchorView => _anchorView;

  void anchorAt(String? view) {
    if (_anchorView == view) return;
    _anchorView = view;
    notifyListeners();
  }

  void _target(BuildContext shown) {
    if (!_disposed) target.value = shown;
  }

  void _untarget(BuildContext shown) {
    if (!_disposed && target.value == shown) target.value = null;
  }

  BridgeReviewMark? get _anchor {
    final action = shown?.action;
    return marks.marks
        .where((mark) => mark.action == action && _pending(mark.action) != null)
        .firstOrNull;
  }

  bool anchorsBlock(String view, String block) =>
      _anchorView == view &&
      switch (_anchor) {
        final mark? =>
          mark.block == block &&
              mark.kind != BridgeReviewMarkKind.row &&
              mark.kind != BridgeReviewMarkKind.cell,
        null => false,
      };

  bool anchorsRow(String view, String table, String row) =>
      _anchorView == view &&
      switch (_anchor) {
        final mark? =>
          mark.block == table &&
              mark.row == row &&
              (mark.kind == BridgeReviewMarkKind.row ||
                  mark.kind == BridgeReviewMarkKind.cell),
        null => false,
      };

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
    target.dispose();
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

class ReviewView extends InheritedWidget {
  const ReviewView({super.key, required this.view, required super.child});

  final String view;

  static String? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ReviewView>()?.view;

  @override
  bool updateShouldNotify(ReviewView old) => view != old.view;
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
  const ReviewMarked({
    super.key,
    required this.view,
    required this.block,
    required this.child,
  });

  final String view;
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
    final viewed = ReviewView(view: view, child: child);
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
                    ? WsMetrics.fwBold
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
        mark == null
            ? viewed
            : Tooltip(
                key: ValueKey('review mark $block'),
                message: review.describe(mark, 'Changed'),
                child: viewed,
              ),
        if (review.anchorsBlock(view, block))
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: ReviewTarget(review: review),
          ),
        if (numbers.isNotEmpty)
          PositionedDirectional(start: -_numberGutter, top: 2, child: shown),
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

class ReviewTarget extends StatefulWidget {
  const ReviewTarget({super.key, required this.review});

  final PageReview review;

  @override
  State<ReviewTarget> createState() => _ReviewTargetState();
}

class _ReviewTargetState extends State<ReviewTarget> {
  @override
  void initState() {
    super.initState();
    _later(() => widget.review._target(context));
  }

  @override
  void dispose() {
    final review = widget.review;
    final shown = context;
    _later(() => review._untarget(shown));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CompositedTransformTarget(
    link: widget.review.link,
    child: const SizedBox(height: 0),
  );
}

void _later(VoidCallback run) => WidgetsBinding.instance
  ..addPostFrameCallback((_) => run())
  ..ensureVisualUpdate();

Widget? reviewRowTarget(BuildContext context, String table, String row) {
  final review = ReviewScope.of(context);
  final view = ReviewView.of(context);
  if (review == null || view == null || !review.anchorsRow(view, table, row)) {
    return null;
  }
  return Positioned(
    left: 0,
    right: 0,
    bottom: 0,
    child: ReviewTarget(review: review),
  );
}

class ReviewLayer extends StatefulWidget {
  const ReviewLayer({super.key, required this.review, required this.scroll});

  final PageReview review;
  final ScrollController scroll;

  @override
  State<ReviewLayer> createState() => _ReviewLayerState();
}

class _ReviewLayerState extends State<ReviewLayer> {
  var _atChange = false;
  var _checking = false;

  @override
  void initState() {
    super.initState();
    widget.review.addListener(_check);
    widget.review.target.addListener(_check);
    widget.scroll.addListener(_check);
    _check();
  }

  @override
  void dispose() {
    widget.review.removeListener(_check);
    widget.review.target.removeListener(_check);
    widget.scroll.removeListener(_check);
    super.dispose();
  }

  void _check() {
    if (_checking) return;
    _checking = true;
    _later(() {
      _checking = false;
      if (!mounted) return;
      final atChange = _changeInView();
      if (atChange != _atChange) setState(() => _atChange = atChange);
    });
  }

  bool _changeInView() {
    final shown = widget.review.target.value;
    if (shown == null || !shown.mounted) return false;
    final target = shown.findRenderObject();
    final own = context.findAncestorRenderObjectOfType<RenderStack>();
    if (target is! RenderBox ||
        !target.attached ||
        own == null ||
        !own.hasSize) {
      return false;
    }
    final at = own.globalToLocal(target.localToGlobal(Offset.zero)).dy;
    return at >= 0 && at <= own.size.height - _popupRoom;
  }

  @override
  Widget build(BuildContext context) {
    final bar = ReviewBar(review: widget.review);
    if (!_atChange) {
      return Positioned(
        left: WsMetrics.space5,
        right: WsMetrics.space5,
        bottom: WsMetrics.space2,
        child: Center(child: bar),
      );
    }
    final direction = Directionality.of(context);
    return Positioned.fill(
      child: ClipRect(
        child: Stack(
          children: [
            Positioned(
              left: 0,
              top: 0,
              child: CompositedTransformFollower(
                link: widget.review.link,
                showWhenUnlinked: false,
                targetAnchor: AlignmentDirectional.bottomEnd.resolve(direction),
                followerAnchor: AlignmentDirectional.topEnd.resolve(direction),
                offset: Offset(
                  direction == TextDirection.ltr ? _overhang : -_overhang,
                  0,
                ),
                child: bar,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

const double _overhang = 10;
const double _popupRoom = 48;

class ReviewBar extends StatelessWidget {
  const ReviewBar({
    super.key,
    required this.review,
    this.keepFocus,
    this.onPage = true,
    this.keep,
    this.revert,
  });

  final PageReview review;
  final FocusNode? keepFocus;
  final bool onPage;
  final Future<void> Function(String action)? keep;
  final Future<void> Function(String action)? revert;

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
      final actions = [for (final step in steps) step.action];
      return ReviewFrame(
        title: names.length == 1 ? names.single : 'Agents',
        what: shown.title,
        at: review.current + 1,
        count: count,
        rim: GlassRim.tide,
        color: ws.tide,
        steps: [
          if (onPage) ...[
            LiquidIconButton(
              key: const Key('review previous'),
              icon: LucideIcons.arrowUp,
              tooltip: 'Previous change',
              onPressed: count > 1 ? () => review.step(-1) : null,
              disabledReason: 'This is the only change',
            ),
            LiquidIconButton(
              key: const Key('review next'),
              icon: LucideIcons.arrowDown,
              tooltip: 'Next change',
              onPressed: count > 1 ? () => review.step(1) : null,
              disabledReason: 'This is the only change',
            ),
          ],
        ],
        keepFocus: keepFocus,
        revert: () => unawaited(
          revert?.call(shown.action) ??
              review.state.revertChanges([shown.action]),
        ),
        keep: () => unawaited(
          keep?.call(shown.action) ?? review.state.keep([shown.action]),
        ),
        more: onPage
            ? GhostButton(
                key: const Key('review keep all'),
                label: 'Keep all on Page',
                onPressed: () => unawaited(review.state.keep(actions)),
              )
            : null,
      );
    },
  );
}

class ReviewFrame extends StatelessWidget {
  const ReviewFrame({
    super.key,
    required this.title,
    required this.what,
    required this.at,
    required this.count,
    required this.revert,
    required this.keep,
    this.rim = GlassRim.neutral,
    this.color,
    this.steps = const [],
    this.keepFocus,
    this.more,
  });

  final String title;
  final String what;
  final int at;
  final int count;
  final VoidCallback revert;
  final VoidCallback keep;
  final GlassRim rim;
  final Color? color;
  final List<Widget> steps;
  final FocusNode? keepFocus;
  final Widget? more;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget rule() => SizedBox(
      height: WsMetrics.space5,
      child: VerticalDivider(width: WsMetrics.space3, color: ws.border),
    );
    return FloatingPanel(
      key: const Key('review bar'),
      rim: rim,
      padding: const EdgeInsetsDirectional.fromSTEB(
        WsMetrics.space4,
        WsMetrics.space2,
        WsMetrics.space2,
        WsMetrics.space2,
      ),
      child: DefaultTextStyle.merge(
        style: TextStyle(
          fontSize: WsMetrics.fsCompact,
          height: WsMetrics.lhCompact / WsMetrics.fsCompact,
          color: ws.textMuted,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: 2,
          children: [
            Text(
              title,
              style: TextStyle(
                color: ws.text,
                fontWeight: WsMetrics.fwSemibold,
              ),
            ),
            Tooltip(
              message: what,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space2,
                ),
                child: Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: '$at',
                        style: TextStyle(
                          color: color ?? ws.text,
                          fontWeight: WsMetrics.fwBold,
                        ),
                      ),
                      TextSpan(text: ' of $count'),
                    ],
                  ),
                  style: const TextStyle(
                    fontFeatures: [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ),
            if (steps.isNotEmpty) ...[rule(), ...steps],
            rule(),
            GhostButton(
              key: const Key('review revert'),
              icon: LucideIcons.undo2,
              label: 'Revert',
              onPressed: revert,
            ),
            PrimaryButton(
              key: const Key('review keep'),
              label: 'Keep',
              focusNode: keepFocus,
              onPressed: keep,
            ),
            ?more,
          ],
        ),
      ),
    );
  }
}

class ReviewCount extends StatelessWidget {
  const ReviewCount({super.key, required this.count, required this.label});

  final int count;
  final String label;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      label: label,
      child: ExcludeSemantics(
        child: Container(
          constraints: const BoxConstraints(minWidth: 18),
          height: 18,
          padding: const EdgeInsets.symmetric(horizontal: 5),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: ws.accent,
            borderRadius: BorderRadius.circular(9),
          ),
          child: Text(
            '$count',
            style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.onAccent),
          ),
        ),
      ),
    );
  }
}
