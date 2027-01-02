import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart' show DateFormat, NumberFormat;

import '../menu.dart' show MenuPlacement;
import '../nice_scale.dart';
import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';
import '../shortcuts/keymap.dart';
import '../told.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chart_painter.dart' show chartNumber;
import 'chart_tip.dart';

const _tickCount = 4;
const _top = 14.0;
const _bottom = 24.0;
const _tipDelay = Duration(milliseconds: 150);

const evenPace = 'Even pace';

class TimeScale(
  final BridgeChart chart,
  final BridgeChartAxis axis,
  final NumberFormat numbers,
  final String locale,
) {
  late final days = [for (final step in axis.steps) DateTime.parse(step)];

  late final List<double?> values = () {
    final known = {for (final point in chart.points) point.label: point.value};
    return [for (final step in axis.steps) known[step]];
  }();

  late final first = values.indexWhere((value) => value != null);
  late final last = values.lastIndexWhere((value) => value != null);

  bool get overTime => chart.setup.overTime;

  double? even(int step) {
    final start = axis.even;
    if (start == null || first < 0 || step < first) return null;
    return start * (1 - (step - first + 1) / (values.length - first));
  }

  String number(double value) => chartNumber(numbers, value);

  String get end =>
      overTime && axis.even != null ? '${said(last)} left' : said(last);

  String short(int step) => switch (axis.unit) {
    .month when step == 0 || days[step].month == 1 => DateFormat.yMMM(
      locale,
    ).format(days[step]),
    .month => DateFormat.MMM(locale).format(days[step]),
    _ => DateFormat.MMMd(locale).format(days[step]),
  };

  String long(int step) => switch (axis.unit) {
    .day => DateFormat.yMMMd(locale).format(days[step]),
    .week => 'Week of ${DateFormat.yMMMd(locale).format(days[step])}',
    .month => DateFormat.yMMMM(locale).format(days[step]),
  };

  String said(int step) => switch (values[step]) {
    final value? => number(value),
    null when step > last && overTime => 'not reached yet',
    null when overTime => 'not known',
    null => 'no value',
  };

  String describe(int step) => '${long(step)}: ${said(step)}';

  String get summary {
    final from = describe(first);
    final until = describe(last);
    final pace = switch (even(last)) {
      final even? => '. The even pace would be ${number(even)}',
      null => '',
    };
    return first == last ? '$from$pace' : '$from, to $until$pace';
  }
}

class const TimeChart({
  super.key,
  required final int picture,
  required final BridgeChart chart,
  required final BridgeChartAxis axis,
  required final NumberFormat numbers,
  required final String locale,
  required final ChartMovesOf moves,
  required final List<BridgeField> fields,
}) extends StatefulWidget {
  @override
  State<TimeChart> createState() => _TimeChartState();
}

class _TimeChartState() extends State<TimeChart> {
  int? _hover;
  late TimeScale _scale = _made();
  TimePlot? _plotted;
  final _moves = <int, BridgeChartMoves>{};
  final _tip = OverlayPortalController(debugLabel: 'Chart tip');
  Timer? _asking;

  TimeScale _made() =>
      TimeScale(widget.chart, widget.axis, widget.numbers, widget.locale);

  @override
  void didUpdateWidget(TimeChart old) {
    super.didUpdateWidget(old);
    _scale = _made();
    if (widget.picture == old.picture) return;
    _moves.clear();
    _ask();
  }

  @override
  void dispose() {
    _asking?.cancel();
    super.dispose();
  }

  void _point(int? step) {
    if (step == _hover) return;
    setState(() => _hover = step);
    step == null ? _tip.hide() : _tip.show();
    _ask();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (!Keys(event.logicalKey).repeating.accepts(event, .instance)) {
      return .ignored;
    }
    final by = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowLeft => -1,
      LogicalKeyboardKey.arrowRight => 1,
      _ => 0,
    };
    if (by == 0) return .ignored;
    final step = ((_hover ?? _scale.first) + by).clamp(
      0,
      _scale.values.length - 1,
    );
    if (step != _hover) {
      _point(step);
      announce(context, _scale.describe(step));
    }
    return .handled;
  }

  void _ask() {
    _asking?.cancel();
    final (step, picture) = (_hover, widget.picture);
    if (step == null ||
        step >= _scale.values.length ||
        _moves.containsKey(step) ||
        _scale.values[step] == null ||
        !_scale.overTime) {
      return;
    }
    _asking = Timer(_tipDelay, () async {
      final moves = await widget.moves(_scale.axis.steps[step]);
      if (!mounted || moves == null || picture != widget.picture) return;
      setState(() => _moves[step] = moves);
    });
  }

  Offset _tipAt(TimePlot plot, int step, OverlayChildLayoutInfo info) {
    final chart = MatrixUtils.transformPoint(info.childPaintTransform, .zero);
    final begins = chart.dx + plot.x(step);
    final ends = chart.dx + plot.x(step + 1);
    for (final (left, right) in [
      (chart.dx, chart.dx + plot.size.width),
      (0.0, info.overlaySize.width),
    ]) {
      final last = right - chartTipWidth;
      if (ends <= last) {
        return Offset(math.min(ends + WsMetrics.space3, last), chart.dy);
      }
      final before = begins - chartTipWidth;
      if (before >= left) {
        return Offset(math.max(before - WsMetrics.space3, left), chart.dy);
      }
    }
    return Offset(ends + WsMetrics.space3, chart.dy);
  }

  @override
  Widget build(BuildContext context) => Focus(
    onFocusChange: (focused) => _point(focused ? _scale.first : null),
    onKeyEvent: _key,
    child: _chart(context),
  );

  Widget _chart(BuildContext context) {
    final ws = context.ws;
    final scale = _scale;
    final style = DefaultTextStyle.of(context).style.copyWith(
      fontSize: WsMetrics.fsCaption,
      color: ws.textFaint,
      fontFeatures: const [.tabularFigures()],
    );
    return LayoutBuilder(
      builder: (context, box) {
        final plot = switch (_plotted) {
          final plot?
              when plot.scale == scale &&
                  plot.size == box.biggest &&
                  plot.style == style =>
            plot,
          _ => _plotted = TimePlot(scale, box.biggest, style),
        };
        final hover = switch (_hover) {
          final step? when step < scale.values.length => step,
          _ => null,
        };
        return MouseRegion(
          onHover: (event) => _point(plot.stepAt(event.localPosition.dx)),
          onExit: (_) => _point(null),
          child: OverlayPortal.overlayChildLayoutBuilder(
            controller: _tip,
            overlayChildBuilder: (context, info) {
              if (hover == null) return const SizedBox.shrink();
              return Positioned.fill(
                child: IgnorePointer(
                  child: CustomSingleChildLayout(
                    delegate: MenuPlacement(
                      _tipAt(plot, hover, info),
                      margin: WsMetrics.space3,
                    ),
                    child: ChartTip(
                      key: const Key('chart tip'),
                      scale: scale,
                      step: hover,
                      moves: _moves[hover],
                      fields: widget.fields,
                    ),
                  ),
                ),
              );
            },
            child: CustomPaint(
              size: .infinite,
              painter: TimeChartPainter(
                plot: plot,
                kind: widget.chart.setup.kind,
                hover: hover,
                color: ws.data1,
                strong: ws.text,
                faint: ws.textFaint,
                grid: ws.border,
              ),
            ),
          ),
        );
      },
    );
  }
}

class TimePlot(final TimeScale scale, final Size size, final TextStyle style) {
  late final (double, double, List<double>) _range = () {
    final values = scale.values.nonNulls;
    final high = math.max(values.fold(0.0, math.max), scale.axis.even ?? 0.0);
    final low = math.min(values.fold(0.0, math.min), scale.axis.even ?? 0.0);
    if (high == low) return (0.0, 1.0, const [0.0]);
    final step = niceStep(high - low, _tickCount);
    final (first, last) = ((low / step).floor(), (high / step).ceil());
    return (
      first * step,
      last * step,
      [for (var tick = first; tick <= last; tick++) tick * step],
    );
  }();

  double get low => _range.$1;
  double get high => _range.$2;
  List<double> get ticks => _range.$3;

  TextPainter text(String shown, [Color? color]) => TextPainter(
    text: TextSpan(
      text: shown,
      style: style.copyWith(color: color),
    ),
    maxLines: 1,
    textDirection: .ltr,
  )..layout();

  late final double left =
      [for (final tick in ticks) text(scale.number(tick)).width]
          .fold(0.0, math.max) +
      WsMetrics.space3;

  late final double right = scale.overTime
      ? [
              text(scale.end).width,
              if (scale.axis.even != null) text(evenPace).width,
            ].fold(0.0, math.max) +
            WsMetrics.space5
      : 0;

  double get width => math.max(1, size.width - left - right);
  double get step => width / scale.values.length;
  double get height => math.max(1, size.height - _top - _bottom);

  double x(num at) => left + at * step;
  double y(double value) => _top + (high - value) / (high - low) * height;

  int? stepAt(double x) {
    final at = ((x - left) / step).floor();
    return at < 0 || at >= scale.values.length ? null : at;
  }

  late final int stride = () {
    final widest = [
      for (var at = 0; at < scale.values.length; at++) text(scale.short(at)),
    ].fold(0.0, (width, label) => math.max(width, label.width));
    return math.max(1, ((widest + WsMetrics.space4) / step).ceil());
  }();
}

class TimeChartPainter({
  required final TimePlot plot,
  required final ChartKind kind,
  required final int? hover,
  required final Color color,
  required final Color strong,
  required final Color faint,
  required final Color grid,
}) extends CustomPainter {
  TimeScale get _scale => plot.scale;

  @override
  void paint(Canvas canvas, Size size) {
    for (final tick in plot.ticks) {
      final y = plot.y(tick);
      canvas.drawLine(
        Offset(plot.left, y),
        Offset(plot.left + plot.width, y),
        Paint()..color = grid,
      );
      final label = plot.text(_scale.number(tick));
      label.paint(
        canvas,
        Offset(
          plot.left - WsMetrics.space3 - label.width,
          y - label.height / 2,
        ),
      );
    }
    for (var at = 0; at < _scale.values.length; at += plot.stride) {
      final label = plot.text(_scale.short(at));
      final x = plot.x(at + 0.5) - label.width / 2;
      label.paint(
        canvas,
        Offset(
          math.max(0, math.min(x, size.width - label.width)),
          size.height - label.height,
        ),
      );
    }
    if (kind == .bar) _bars(canvas);
    _even(canvas);
    if (kind != .bar) _line(canvas);
    if (_scale.overTime) _end(canvas);
  }

  void _even(Canvas canvas) {
    final start = _scale.axis.even;
    if (start == null) return;
    final from = Offset(plot.x(_scale.first), plot.y(start));
    final to = Offset(plot.x(_scale.values.length), plot.y(0));
    final length = (to - from).distance;
    final paint = Paint()
      ..color = faint
      ..strokeWidth = 1.5;
    for (var at = 0.0; at < length; at += 8) {
      canvas.drawLine(
        Offset.lerp(from, to, at / length)!,
        Offset.lerp(from, to, math.min(1, (at + 4) / length))!,
        paint,
      );
    }
    final label = plot.text(evenPace);
    label.paint(canvas, to + Offset(WsMetrics.space3, -label.height));
  }

  void _bars(Canvas canvas) {
    final width = math.min(plot.step * 0.7, 64.0);
    final base = plot.y(0);
    for (final (at, value) in _scale.values.indexed) {
      if (value == null) continue;
      final x = plot.x(at + 0.5);
      final y = plot.y(value);
      canvas.drawRect(
        .fromLTRB(
          x - width / 2,
          math.min(y, base),
          x + width / 2,
          math.max(y, base),
        ),
        Paint()..color = at == hover ? color : color.withValues(alpha: 0.85),
      );
    }
  }

  void _line(Canvas canvas) {
    final path = Path();
    final dots = <(int, Offset)>[];
    var open = false;
    for (final (at, value) in _scale.values.indexed) {
      if (value == null) {
        open = false;
        continue;
      }
      final y = plot.y(value);
      final x = plot.x(_scale.overTime ? at : at + 0.5);
      open ? path.lineTo(x, y) : path.moveTo(x, y);
      if (_scale.overTime) {
        path.lineTo(plot.x(at + 1), y);
      } else {
        dots.add((at, Offset(x, y)));
      }
      open = true;
    }
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = .stroke
        ..strokeJoin = .round
        ..strokeWidth = 2,
    );
    final all = plot.step >= 12;
    for (final (at, dot) in dots) {
      if (all || dots.length == 1) {
        canvas.drawCircle(dot, 3, Paint()..color = color);
      } else if (at == hover) {
        canvas.drawCircle(dot, 4, Paint()..color = color);
      }
    }
    if (hover case final at? when _scale.overTime) {
      if (_scale.values[at] case final value?) {
        final x = plot.x(at + 0.5);
        canvas.drawCircle(Offset(x, plot.y(value)), 4, Paint()..color = color);
      }
    }
  }

  void _end(Canvas canvas) {
    final value = _scale.values[_scale.last]!;
    final at = Offset(plot.x(_scale.last + 1), plot.y(value));
    if (kind == .line) canvas.drawCircle(at, 4, Paint()..color = color);
    final label = plot.text(_scale.end, strong);
    final low = plot.y(0) - 2 * label.height;
    final y = at.dy - label.height / 2;
    final beside =
        _scale.axis.even != null && plot.x(_scale.values.length) <= at.dx + 1;
    label.paint(
      canvas,
      Offset(at.dx + WsMetrics.space3, beside ? math.min(y, low) : y),
    );
  }

  @override
  bool shouldRepaint(TimeChartPainter old) =>
      old.plot != plot ||
      old.kind != kind ||
      old.hover != hover ||
      old.color != color ||
      old.grid != grid;
}
