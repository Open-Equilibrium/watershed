import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderStack;

import '../addressed_text.dart';
import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/glass.dart' show GlassRim;
import '../theme/icons.dart';
import '../theme/light_seam.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'history_dialog.dart' show agentName, whenOf;
import 'reread.dart';
import 'revert_work.dart';
import 'workspace_state.dart';

typedef _Place = ({
  BridgeReviewMarkKind? kind,
  String block,
  String? row,
  String? field,
  String? option,
});

_Place _placeOf(BridgeReviewMark mark) => (
  kind: mark.kind,
  block: mark.block,
  row: mark.row,
  field: mark.field,
  option: mark.option,
);

_Place _inRow(String table, String row) =>
    (kind: null, block: table, row: row, field: null, option: null);

SeamChange _changeOf(BridgePending pending) =>
    (id: pending.action, at: pending.at);

class PageReview(
  final WorkspaceState state,
  final String page,
  var List<HostAgent> agents,
) extends ChangeNotifier {
  this {
    state.reviews.addListener(_changed);
    _sort();
    unawaited(_read());
  }

  BridgeReviewMarks marks = const BridgeReviewMarks(created: null, marks: []);
  String? _shown;
  int _at = 0;
  late final _read = Reread(_readMarks);
  bool _disposed = false;

  var _pendings = const <String, BridgePending>{};
  var _places = const <_Place, BridgeReviewMark>{};
  var _numbers = const <String, List<int>>{};
  var _steps = const <BridgePending>[];

  List<BridgePending> get steps => _steps;

  void _sort() {
    _pendings = {
      for (final pending in state.reviews.value) pending.action: pending,
    };
    _steps = [
      for (final pending in state.reviews.value)
        if (shows(pending) && pending.action != marks.created) pending,
    ];
    final numbers = {
      for (final (index, step) in _steps.indexed) step.action: index + 1,
    };
    final places = <_Place, BridgeReviewMark>{};
    final byBlock = <String, Set<int>>{};
    for (final mark in marks.marks) {
      if (!_pendings.containsKey(mark.action)) continue;
      final BridgeReviewMark(:block, :row) = mark;
      places.putIfAbsent(_placeOf(mark), () => mark);
      if (row != null) {
        places.putIfAbsent(_inRow(block, row), () => mark);
      }
      if (numbers[mark.action] case final number?) {
        (byBlock[block] ??= {}).add(number);
      }
    }
    _places = places;
    _numbers = byBlock.map(
      (block, numbers) => MapEntry(block, numbers.toList()..sort()),
    );
  }

  @protected
  bool shows(BridgePending pending) => pending.pages.contains(page);

  @protected
  Future<BridgeReviewMarks> readMarks() =>
      state.workspace.reviewMarks(page: page);

  BridgePending? get created => state.reviews.value
      .where((pending) => pending.action == marks.created)
      .firstOrNull;

  int get current => _index(steps);

  int _index(List<BridgePending> steps) {
    if (steps.isEmpty) return 0;
    final found = steps.indexWhere((step) => step.action == _shown);
    return found >= 0 ? found : _at.clamp(0, steps.length - 1);
  }

  BridgePending? get shown {
    final steps = this.steps;
    return steps.elementAtOrNull(_index(steps));
  }

  void step(int by) {
    final steps = this.steps;
    if (steps.isEmpty) return;
    _at = (_index(steps) + by) % steps.length;
    _shown = steps[_at].action;
    notifyListeners();
  }

  void _changed() {
    _sort();
    unawaited(_read());
  }

  Future<void> _readMarks() async {
    if (state.unsaved.holds(page)) return;
    try {
      final found = await readMarks();
      if (_disposed) return;
      marks = found;
      _sort();
      notifyListeners();
    } on Object catch (error) {
      if (!_disposed) state.readFailed(error);
    }
  }

  BridgePending? _pending(String action) => _pendings[action];

  BridgeReviewMark? _find(
    BridgeReviewMarkKind kind,
    String block, {
    String? row,
    String? field,
    String? option,
  }) =>
      _places[(
        kind: kind,
        block: block,
        row: row,
        field: field,
        option: option,
      )];

  BridgeReviewMark? block(String block) => _find(.block, block);

  BridgeReviewMark? row(String table, String row) =>
      _find(.row, table, row: row);

  BridgeReviewMark? cell(String table, String row, String field) =>
      _find(.cell, table, row: row, field: field);

  BridgeReviewMark? field(String table, String field) =>
      _find(.field, table, field: field);

  BridgeReviewMark? option(String table, String field, String option) =>
      _find(.option, table, field: field, option: option);

  BridgeReviewMark? inRow(String table, String row) =>
      _places[_inRow(table, row)];

  SeamChange? get change => switch (shown) {
    final shown? => _changeOf(shown),
    null => null,
  };

  SeamChange changeOf(BridgeReviewMark mark) =>
      _changeOf(_pending(mark.action)!);

  List<BridgeReviewMark> removed(String table) => [
    for (final mark in marks.marks)
      if (mark.kind == .removed &&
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
    return marks.marks.where((mark) => mark.action == action).firstOrNull;
  }

  bool anchorsBlock(String view, String block) =>
      _anchorView == view &&
      switch (_anchor) {
        final mark? =>
          mark.block == block && mark.kind != .row && mark.kind != .cell,
        null => false,
      };

  bool anchorsRow(String view, String table, String row) =>
      _anchorView == view &&
      switch (_anchor) {
        final mark? =>
          mark.block == table &&
              mark.row == row &&
              (mark.kind == .row || mark.kind == .cell),
        null => false,
      };

  List<int> numbersAt(String block) => _numbers[block] ?? const [];

  @override
  void dispose() {
    _disposed = true;
    target.dispose();
    state.reviews.removeListener(_changed);
    super.dispose();
  }
}

class const ReviewScope({
  super.key,
  required PageReview review,
  required super.child,
}) extends InheritedNotifier<PageReview> {
  this : super(notifier: review);

  static PageReview? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ReviewScope>()?.notifier;
}

class const ReviewView({
  super.key,
  required final String view,
  required super.child,
}) extends InheritedWidget {
  static String? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ReviewView>()?.view;

  @override
  bool updateShouldNotify(ReviewView old) => view != old.view;
}

const _valueRoom = EdgeInsets.symmetric(horizontal: 4, vertical: 1);
const _blockRoom = EdgeInsets.symmetric(
  horizontal: WsMetrics.space2,
  vertical: WsMetrics.space1,
);
const _overBorder = EdgeInsets.all(-1);

Widget reviewedCell(
  BuildContext context,
  String table,
  String row,
  String field,
  Widget child, {
  required BridgeFieldKind kind,
  required BridgeCell? value,
  bool fills = false,
}) {
  final review = ReviewScope.of(context);
  if (review == null) return child;
  final cell = review.cell(table, row, field);
  final mark = cell ?? review.row(table, row);
  if (mark == null) return child;
  final empty =
      !fills &&
      kind != .checkbox &&
      (value == null || value.kind == .empty || value.text == '');
  final tag = kind == .select && !empty;
  return Tooltip(
    key: ValueKey('review cell $row $field'),
    message: review.describe(mark, cell != null ? 'Changed' : 'Added'),
    child: cell == null
        ? child
        : LightSeam(
            lights: review.state.seamLights,
            change: review.changeOf(cell),
            radius: tag ? WsMetrics.radius : 2,
            room: tag ? .zero : _valueRoom,
            child: empty
                ? SizedBox(
                    width: .infinity,
                    height: WsMetrics.lhCompact,
                    child: child,
                  )
                : child,
          ),
  );
}

Widget _reviewedName(
  PageReview? review,
  BridgeReviewMark? mark,
  Key key,
  Widget child,
) {
  if (review == null || mark == null) return child;
  final what = switch (mark.renamedFrom) {
    _ when mark.added => 'Added',
    final from? => 'Renamed from $from',
    null => 'Changed',
  };
  return Align(
    alignment: .centerStart,
    child: Tooltip(
      key: key,
      message: review.describe(mark, what),
      child: LightSeam(
        lights: review.state.seamLights,
        change: review.changeOf(mark),
        room: _valueRoom,
        radius: 2,
        child: child,
      ),
    ),
  );
}

Widget reviewedField(
  BuildContext context,
  String table,
  String field,
  Widget child,
) {
  final review = ReviewScope.of(context);
  final mark = review?.field(table, field);
  return _reviewedName(review, mark, ValueKey('review field $field'), child);
}

Widget reviewedOption(
  BuildContext context,
  String table,
  String field,
  String option,
  Widget child,
) {
  final review = ReviewScope.of(context);
  final mark = review?.option(table, field, option);
  return _reviewedName(review, mark, ValueKey('review option $option'), child);
}

Widget? reviewedRow(BuildContext context, String table, String row) {
  final review = ReviewScope.of(context);
  final mark = review?.row(table, row);
  if (review == null || mark == null) return null;
  return LightSeam(
    key: ValueKey('review row $row'),
    lights: review.state.seamLights,
    change: review.changeOf(mark),
    child: const SizedBox.expand(),
  );
}

Widget reviewedCard(
  BuildContext context,
  String table,
  String row,
  Widget child,
) {
  final review = ReviewScope.of(context);
  final mark = review?.inRow(table, row);
  if (review == null || mark == null) return child;
  return Tooltip(
    key: ValueKey('review card $row'),
    message: review.describe(mark, mark.kind == .row ? 'Added' : 'Changed'),
    child: LightSeam(
      lights: review.state.seamLights,
      change: review.changeOf(mark),
      room: _overBorder,
      child: child,
    ),
  );
}

class const ReviewRemoved({super.key, required final String table})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final review = ReviewScope.of(context);
    final removed = review?.removed(table) ?? const [];
    if (review == null || removed.isEmpty) return const SizedBox.shrink();
    final ws = context.ws;
    final by = {for (final mark in removed) review.byOf(mark.action)};
    final count = removed.length;
    return Align(
      alignment: .centerStart,
      child: Tooltip(
        message: [for (final mark in removed) review.describe(mark, 'Removed')]
            .join('\n'),
        child: Padding(
          key: ValueKey('review removed $table'),
          padding: const .all(WsMetrics.space3),
          child: LightSeam(
            lights: review.state.seamLights,
            change: review.changeOf(removed.first),
            child: Container(
              padding: const .symmetric(horizontal: 7, vertical: 3),
              decoration: roundedBox(ws.recess),
              child: Text(
                '$count ${count == 1 ? 'row' : 'rows'} removed by '
                '${by.length == 1 ? by.single : 'agents'}',
                style: compactStyle(ws.textMuted),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class const ReviewMarked({
  super.key,
  required final String view,
  required final String block,
  required final Widget child,
}) extends StatelessWidget {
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
              textAlign: .center,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                height: WsMetrics.lhCompact / WsMetrics.fsCompact,
                fontWeight: number == current
                    ? WsMetrics.fwBold
                    : WsMetrics.fwSemibold,
                color: ws.tide,
                fontFeatures: const [.tabularFigures()],
              ),
            ),
          ),
      ],
    );
    return Stack(
      clipBehavior: .none,
      children: [
        mark == null
            ? viewed
            : Tooltip(
                key: ValueKey('review mark $block'),
                message: review.describe(mark, 'Changed'),
                child: viewed,
              ),
        if (mark != null)
          Positioned.fill(
            child: LightSeam(
              key: ValueKey('review seam $block'),
              lights: review.state.seamLights,
              change: review.changeOf(mark),
              room: _blockRoom,
              radius: 1,
              child: const SizedBox.expand(),
            ),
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

class const ReviewBanner({super.key, required final PageReview review})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: review,
    builder: (context, _) {
      final created = review.created;
      if (created == null) return const SizedBox.shrink();
      final ws = context.ws;
      return Padding(
        key: const Key('review banner'),
        padding: const .symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space3,
        ),
        child: LightSeam(
          lights: review.state.seamLights,
          change: _changeOf(created),
          child: Container(
            decoration: roundedBox(ws.subtle),
            padding: const EdgeInsetsDirectional.only(
              start: WsMetrics.space4,
              end: WsMetrics.space2,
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
                          children: addressedSpans(
                            context,
                            review.nameOf(created.actor),
                          ),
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
                    style: compactStyle(ws.text),
                  ),
                ),
                SecondaryButton(
                  key: const Key('review banner revert'),
                  label: 'Revert',
                  onPressed: () => unawaited(
                    revertAsking(context, review.state, [
                      created.action,
                    ], by: review.nameOf(created.actor)),
                  ),
                ),
                PrimaryButton(
                  key: const Key('review banner keep'),
                  label: 'Keep',
                  onPressed: () =>
                      unawaited(review.state.keep([created.action])),
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}

class const ReviewTarget({super.key, required final PageReview review})
    extends StatefulWidget {
  @override
  State<ReviewTarget> createState() => _ReviewTargetState();
}

class _ReviewTargetState() extends State<ReviewTarget> {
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

class const ReviewLayer({
  super.key,
  required final PageReview review,
  required final ScrollController scroll,
}) extends StatefulWidget {
  @override
  State<ReviewLayer> createState() => _ReviewLayerState();
}

class _ReviewLayerState() extends State<ReviewLayer> {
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
    final at = own.globalToLocal(target.localToGlobal(.zero)).dy;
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
                offset: Offset(direction == .ltr ? _overhang : -_overhang, 0),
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

class const ReviewBar({
  super.key,
  required final PageReview review,
  final FocusNode? keepFocus,
  final bool onPage = true,
  final Future<void> Function(String action)? keep,
  final Future<void> Function(String action)? revert,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([review, review.state.reviews]),
    builder: (context, _) {
      final steps = review.steps;
      if (steps.isEmpty) return const SizedBox.shrink();
      final index = review._index(steps);
      final shown = steps[index];
      final ws = context.ws;
      final names = {for (final step in steps) review.nameOf(step.actor)};
      final count = steps.length;
      final actions = [for (final step in steps) step.action];
      return ReviewFrame(
        title: names.length == 1 ? names.single : 'Agents',
        what: shown.title,
        at: index + 1,
        count: count,
        rim: .tide,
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
              revertAsking(context, review.state, [
                shown.action,
              ], by: review.nameOf(shown.actor)),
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

class const ReviewFrame({
  super.key,
  required final String title,
  required final String what,
  required final int at,
  required final int count,
  required final VoidCallback revert,
  required final VoidCallback keep,
  final GlassRim rim = .neutral,
  final Color? color,
  final List<Widget> steps = const [],
  final FocusNode? keepFocus,
  final Widget? more,
}) extends StatelessWidget {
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
      padding: const .fromSTEB(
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
          mainAxisSize: .min,
          spacing: 2,
          children: [
            AddressedText(
              title,
              style: TextStyle(
                color: ws.text,
                fontWeight: WsMetrics.fwSemibold,
              ),
            ),
            Tooltip(
              message: what,
              child: Padding(
                padding: const .symmetric(horizontal: WsMetrics.space2),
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
                  style: const TextStyle(fontFeatures: [.tabularFigures()]),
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

class const ReviewCount({
  super.key,
  required final int count,
  required final String label,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      label: label,
      child: ExcludeSemantics(
        child: Container(
          constraints: const BoxConstraints(minWidth: 18),
          height: 18,
          padding: const .symmetric(horizontal: 5),
          alignment: .center,
          decoration: BoxDecoration(
            color: ws.accent,
            borderRadius: .circular(9),
          ),
          child: Text('$count', style: smallStyle(ws.onAccent)),
        ),
      ),
    );
  }
}
