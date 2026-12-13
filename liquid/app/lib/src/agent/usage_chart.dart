import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/usage.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _tickCount = 4;
const _height = 180.0;
const _axisWidth = 56.0;

typedef UsageSeries = ({String provider, String name, Color color});

double slotX(int index, int count, double axis, double plot) =>
    axis + (count < 2 ? plot / 2 : plot * index / (count - 1));

String _hourKey(DateTime at) {
  final utc = at.toUtc();
  return DateTime.utc(utc.year, utc.month, utc.day, utc.hour).toIso8601String();
}

({double max, List<double> ticks}) niceScale(double peak, int count) {
  if (peak <= 0) return (max: 0, ticks: const [0]);
  final raw = peak / count;
  final magnitude = math
      .pow(10, (math.log(raw) / math.ln10).floor())
      .toDouble();
  final normalized = raw / magnitude;
  final step =
      (normalized > 5
          ? 10
          : normalized > 2
          ? 5
          : normalized > 1
          ? 2
          : 1) *
      magnitude;
  final max = (peak / step).ceil() * step;
  return (
    max: max,
    ticks: [for (var tick = 0.0; tick <= max + step / 2; tick += step) tick],
  );
}

class UsageChart extends StatefulWidget {
  const UsageChart({
    super.key,
    required this.heading,
    required this.points,
    required this.series,
    required this.cost,
    required this.hourly,
    required this.days,
    required this.format,
  });

  final int days;

  final String heading;
  final List<BridgeUsagePoint> points;
  final List<UsageSeries> series;
  final bool cost;
  final bool hourly;
  final String Function(double value) format;

  @override
  State<UsageChart> createState() => _UsageChartState();
}

class _UsageChartState extends State<UsageChart> {
  int? _hover;

  List<String> get _slots {
    final now = DateTime.now();
    if (widget.hourly) {
      return [
        for (var ago = 24; ago >= 0; ago--)
          _hourKey(now.subtract(Duration(hours: ago))),
      ];
    }
    final format = DateFormat('yyyy-MM-dd');
    return [
      for (var ago = widget.days - 1; ago >= 0; ago--)
        format.format(DateTime(now.year, now.month, now.day - ago)),
    ];
  }

  String _keyOf(BridgeUsagePoint point) {
    if (!widget.hourly) return point.at;
    final at = DateTime.tryParse(point.at);
    return at == null ? point.at : _hourKey(at);
  }

  double _value(BridgeUsagePoint point) =>
      widget.cost ? point.costUsd : point.totalTokens.toDouble();

  Map<String, List<double>> _values(List<String> slots) => {
    for (final series in widget.series)
      series.provider: [
        for (final slot in slots)
          widget.points
              .where((p) => _keyOf(p) == slot && p.provider == series.provider)
              .fold(0.0, (sum, p) => sum + _value(p)),
      ],
  };

  String _label(String slot) {
    final at = DateTime.tryParse(slot)?.toLocal();
    if (at == null) return slot;
    return widget.hourly
        ? DateFormat('HH:mm').format(at)
        : DateFormat('MMM d').format(at).toUpperCase();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final slots = _slots;
    final values = _values(slots);
    final peak = values.values.expand((v) => v).fold(0.0, math.max);
    final scale = niceScale(peak, _tickCount);
    final muted = TextStyle(fontSize: WsMetrics.fsCaption, color: ws.textMuted);
    final summary = [
      for (final (index, slot) in slots.indexed)
        '${_label(slot)}: ${[for (final series in widget.series) '${series.name} ${widget.format(values[series.provider]![index])}'].join(', ')}',
    ].join('; ');
    final hover = _hover;
    return Semantics(
      label: '${widget.heading} by provider. $summary',
      child: ExcludeSemantics(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: WsMetrics.space2,
          children: [
            SizedBox(
              height: _height,
              child: LayoutBuilder(
                builder: (context, box) {
                  final plot = box.maxWidth - _axisWidth;
                  int? slotAt(double x) {
                    if (slots.isEmpty || plot <= 0) return null;
                    if (slots.length == 1) return 0;
                    final step = plot / (slots.length - 1);
                    return ((x - _axisWidth) / step).round().clamp(
                      0,
                      slots.length - 1,
                    );
                  }

                  return MouseRegion(
                    onHover: (event) =>
                        setState(() => _hover = slotAt(event.localPosition.dx)),
                    onExit: (_) => setState(() => _hover = null),
                    child: Stack(
                      clipBehavior: Clip.none,
                      children: [
                        Positioned.fill(
                          child: CustomPaint(
                            painter: _ChartPainter(
                              slots: slots.length,
                              series: [
                                for (final series in widget.series)
                                  (series.color, values[series.provider]!),
                              ],
                              max: scale.max,
                              ticks: scale.ticks,
                              grid: ws.border,
                              guide: ws.textFaint,
                              hover: hover,
                              axis: _axisWidth,
                            ),
                          ),
                        ),
                        for (final tick in scale.ticks)
                          Positioned(
                            left: 0,
                            width: _axisWidth - WsMetrics.space2,
                            top: scale.max == 0
                                ? _height - 8
                                : (_height - 8) * (1 - tick / scale.max),
                            child: Text(
                              widget.format(tick),
                              textAlign: TextAlign.right,
                              style: muted,
                            ),
                          ),
                        if (hover != null && hover < slots.length)
                          Positioned(
                            left: math.min(
                              slotX(hover, slots.length, _axisWidth, plot) +
                                  WsMetrics.space3,
                              box.maxWidth - 180,
                            ),
                            top: 0,
                            child: _Tip(
                              label: _label(slots[hover]),
                              rows: [
                                for (final series in widget.series)
                                  (series, values[series.provider]![hover]),
                              ],
                              format: widget.format,
                            ),
                          ),
                      ],
                    ),
                  );
                },
              ),
            ),
            if (slots.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(left: _axisWidth),
                child: Row(
                  children: [
                    Text(_label(slots.first), style: muted),
                    const Spacer(),
                    if (slots.length > 2)
                      Text(_label(slots[slots.length ~/ 2]), style: muted),
                    const Spacer(),
                    if (slots.length > 1)
                      Text(_label(slots.last), style: muted),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _Tip extends StatelessWidget {
  const _Tip({required this.label, required this.rows, required this.format});

  final String label;
  final List<(UsageSeries, double)> rows;
  final String Function(double value) format;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final small = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.text);
    final total = rows.fold(0.0, (sum, row) => sum + row.$2);
    return Container(
      width: 170,
      padding: const EdgeInsets.all(WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.surface,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          Text(label, style: small.copyWith(color: ws.textMuted)),
          for (final (series, value) in rows)
            Row(
              spacing: WsMetrics.space2,
              children: [
                Container(
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(
                    color: series.color,
                    shape: BoxShape.circle,
                  ),
                ),
                Expanded(child: Text(series.name, style: small)),
                Text(format(value), style: small),
              ],
            ),
          Divider(height: 1, color: ws.border),
          Row(
            children: [
              Expanded(child: Text('Total', style: small)),
              Text(format(total), style: small),
            ],
          ),
        ],
      ),
    );
  }
}

class _ChartPainter extends CustomPainter {
  _ChartPainter({
    required this.slots,
    required this.series,
    required this.max,
    required this.ticks,
    required this.grid,
    required this.guide,
    required this.hover,
    required this.axis,
  });

  final int slots;
  final List<(Color, List<double>)> series;
  final double max;
  final List<double> ticks;
  final Color grid;
  final Color guide;
  final int? hover;
  final double axis;

  @override
  void paint(Canvas canvas, Size size) {
    final plot = size.width - axis;
    final height = size.height - 8;
    double x(int index) => slotX(index, slots, axis, plot);
    double y(double value) => max == 0 ? height : height * (1 - value / max);
    final gridPaint = Paint()
      ..color = grid
      ..strokeWidth = 1;
    for (final tick in ticks) {
      canvas.drawLine(
        Offset(axis, y(tick)),
        Offset(size.width, y(tick)),
        gridPaint,
      );
    }
    for (final (color, values) in series) {
      if (values.isEmpty) continue;
      final line = Path()..moveTo(x(0), y(values.first));
      for (var index = 1; index < values.length; index++) {
        final previous = Offset(x(index - 1), y(values[index - 1]));
        final next = Offset(x(index), y(values[index]));
        final middle = (previous.dx + next.dx) / 2;
        line.cubicTo(middle, previous.dy, middle, next.dy, next.dx, next.dy);
      }
      final area = Path.from(line)
        ..lineTo(x(values.length - 1), height)
        ..lineTo(x(0), height)
        ..close();
      canvas.drawPath(area, Paint()..color = color.withValues(alpha: 0.12));
      canvas.drawPath(
        line,
        Paint()
          ..color = color
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2,
      );
    }
    final at = hover;
    if (at != null && at < slots) {
      canvas.drawLine(
        Offset(x(at), 0),
        Offset(x(at), height),
        Paint()
          ..color = guide
          ..strokeWidth = 1,
      );
    }
  }

  @override
  bool shouldRepaint(_ChartPainter old) =>
      old.slots != slots ||
      old.max != max ||
      old.hover != hover ||
      old.series != series;
}
