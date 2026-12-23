import 'dart:math' as math;

double niceStep(double span, int count) {
  final raw = span / count;
  final magnitude = math
      .pow(10, (math.log(raw) / math.ln10).floor())
      .toDouble();
  final normalized = raw / magnitude;
  return (normalized > 5
          ? 10
          : normalized > 2
          ? 5
          : normalized > 1
          ? 2
          : 1) *
      magnitude;
}

({double max, List<double> ticks}) niceScale(double peak, int count) {
  if (peak <= 0) return (max: 0, ticks: const [0]);
  final step = niceStep(peak, count);
  final max = (peak / step).ceil() * step;
  return (
    max: max,
    ticks: [for (var tick = 0.0; tick <= max + step / 2; tick += step) tick],
  );
}
