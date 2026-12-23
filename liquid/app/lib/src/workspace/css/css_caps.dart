const smallCap = 0.7;

const _asked = ['c2sc', 'c2pc', 'unic', 'smcp', 'pcap'];

String? capsOf(List<String> features) =>
    _asked.where(features.contains).firstOrNull;

Iterable<(String, bool)> smallCaps(String text, String caps) sync* {
  final run = StringBuffer();
  bool? held;
  var small = false;
  for (final code in text.runes) {
    final char = String.fromCharCode(code);
    final upper = char.toUpperCase();
    final lower = upper != char;
    if (held != null && lower != held) {
      yield ('$run', small);
      run.clear();
    }
    held = lower;
    small = switch (caps) {
      'c2sc' || 'c2pc' => true,
      'unic' => !lower,
      _ => lower,
    };
    final raised = caps != 'unic' && upper.length == char.length;
    run.write(raised ? upper : char);
  }
  if (held != null) yield ('$run', small);
}
