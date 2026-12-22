import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../height_handle.dart';
import '../rust/api/command_output.dart';
import '../terminal/terminal_theme.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef OpenOutput = Stream<BridgeCommandOutput> Function(int item);

class StoredCommandOutput extends StatefulWidget {
  const StoredCommandOutput(this.output, {super.key, required this.resizable});

  static BridgeCommandOutput Function(String output) read = (output) =>
      storedOutput(text: output);

  final String output;
  final bool resizable;

  @override
  State<StoredCommandOutput> createState() => _StoredCommandOutputState();
}

class _StoredCommandOutputState extends State<StoredCommandOutput> {
  late var _shown = StoredCommandOutput.read(widget.output);

  @override
  void didUpdateWidget(StoredCommandOutput old) {
    super.didUpdateWidget(old);
    if (old.output != widget.output) {
      _shown = StoredCommandOutput.read(widget.output);
    }
  }

  @override
  Widget build(BuildContext context) =>
      CommandOutput(_shown, resizable: widget.resizable);
}

class LiveCommandOutput extends StatefulWidget {
  const LiveCommandOutput(this.open, {super.key});

  final Stream<BridgeCommandOutput> Function() open;

  @override
  State<LiveCommandOutput> createState() => _LiveCommandOutputState();
}

class _LiveCommandOutputState extends State<LiveCommandOutput> {
  StreamSubscription<BridgeCommandOutput>? _frames;
  BridgeCommandOutput? _output;
  Object? _problem;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!Visibility.of(context)) {
      _stop();
    } else if (_frames == null && (_output?.running ?? true)) {
      _open();
    }
  }

  void _open() {
    _problem = null;
    _frames = widget.open().listen(
      (output) => setState(() {
        _output = output;
        _problem = null;
      }),
      onError: (Object error) => setState(() => _problem = error),
      onDone: () => _frames = null,
    );
  }

  void _retry() {
    _stop();
    setState(_open);
  }

  @override
  void dispose() {
    _stop();
    super.dispose();
  }

  void _stop() {
    unawaited(_frames?.cancel());
    _frames = null;
  }

  @override
  Widget build(BuildContext context) {
    final output = _output;
    final shown = output != null && output.text.isNotEmpty
        ? CommandOutput(output)
        : null;
    if (_problem case final problem?) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          ?shown,
          Row(
            spacing: WsMetrics.space2,
            children: [
              Flexible(
                child: Text(
                  "Couldn't load output: $problem",
                  style: smallStyle(context.ws.danger),
                ),
              ),
              GhostButton(label: 'Retry', onPressed: _retry),
            ],
          ),
        ],
      );
    }
    if (shown != null) return shown;
    if (output == null) return const OutputNote('Loading output…');
    return output.running
        ? const SizedBox.shrink()
        : const OutputNote('No output.');
  }
}

class OutputNote extends StatelessWidget {
  const OutputNote(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text,
    style: smallStyle(context.ws.textMuted)
        .copyWith(fontStyle: FontStyle.italic),
  );
}

class CommandOutput extends StatefulWidget {
  const CommandOutput(this.output, {super.key, this.resizable = true});

  final BridgeCommandOutput output;
  final bool resizable;

  @override
  State<CommandOutput> createState() => _CommandOutputState();
}

class _CommandOutputState extends State<CommandOutput> {
  static const _followed = 8.0;
  static const _least = 16.0;
  static const _usual = 320.0;
  static const _most = 640.0;

  final _scroll = ScrollController();
  final _box = GlobalKey();
  var _parts = <int, _Part>{};
  double? _height;
  var _measured = _usual;
  var _following = true;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    MediaQuery.sizeOf(context);
    _settle();
  }

  @override
  void didUpdateWidget(CommandOutput old) {
    super.didUpdateWidget(old);
    if (old.output == widget.output) return;
    _read();
    _settle();
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _read() {
    final BridgeCommandOutput(:text, :styles, firstLine: line) = widget.output;
    final end = text.endsWith('\n') ? text.length - 1 : text.length;
    final parts = <int, _Part>{};
    var style = 0;
    var number = line.toInt();
    var start = 0;
    while (start <= end) {
      final index = number ~/ _Part.lines;
      var stop = start - 1;
      do {
        final next = text.indexOf('\n', stop + 1);
        stop = next < 0 || next > end ? end : next;
        number++;
      } while (stop < end && number % _Part.lines != 0);
      while (style + 1 < styles.length && styles[style + 1].start <= start) {
        style++;
      }
      final runs = [
        for (
          var at = style;
          at < styles.length && styles[at].start < stop;
          at++
        )
          (
            at: math.max(0, styles[at].start.toInt() - start),
            pen: _pen(styles[at]),
          ),
      ];
      final part = _Part(
        key: ValueKey(index),
        text: text.substring(start, stop),
        runs: runs,
      );
      final old = _parts[index];
      parts[index] = old != null && old.shows(part) ? old : part;
      start = stop + 1;
    }
    _parts = parts;
  }

  void _settle() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!mounted) return;
    if (_following && _scroll.hasClients) {
      _scroll.jumpTo(_scroll.position.maxScrollExtent);
    }
    final height = _box.currentContext?.size?.height;
    if (height != null && height != _measured) {
      setState(() => _measured = height);
    }
  });

  bool _scrolled(ScrollNotification notification) {
    if (notification is ScrollUpdateNotification) {
      _following = notification.metrics.extentAfter <= _followed;
    }
    return false;
  }

  void _resize(double? height) {
    setState(() => _height = height);
    _settle();
  }

  @override
  Widget build(BuildContext context) {
    final most = math.min(
      _most,
      (MediaQuery.sizeOf(context).height * 0.6).floorToDouble(),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ConstrainedBox(
          key: _box,
          constraints: _height == null
              ? BoxConstraints(maxHeight: math.min(_usual, most))
              : BoxConstraints.tightFor(height: math.min(_height!, most)),
          child: NotificationListener<ScrollNotification>(
            onNotification: _scrolled,
            child: Scrollbar(
              controller: _scroll,
              child: SingleChildScrollView(
                key: const Key('command output'),
                controller: _scroll,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (widget.output.truncated)
                      const OutputNote('Earlier output not shown'),
                    ..._parts.values,
                  ],
                ),
              ),
            ),
          ),
        ),
        if (widget.resizable)
          HeightHandle(
            key: const Key('command output height'),
            label: 'Resize command output',
            height: _measured,
            min: _least,
            max: most,
            focusable: true,
            onResize: _resize,
            onReset: () => _resize(null),
          ),
      ],
    );
  }
}

typedef _Pen = ({
  int? foreground,
  int? background,
  bool bold,
  bool dim,
  bool italic,
  bool underline,
  bool strike,
  bool inverse,
});

_Pen _pen(BridgeOutputStyle style) => (
  foreground: style.foreground?.toInt(),
  background: style.background?.toInt(),
  bold: style.bold,
  dim: style.dim,
  italic: style.italic,
  underline: style.underline,
  strike: style.strike,
  inverse: style.inverse,
);

class _Part extends StatelessWidget {
  const _Part({super.key, required this.text, required this.runs});

  static const lines = 64;

  final String text;
  final List<({int at, _Pen pen})> runs;

  bool shows(_Part other) => text == other.text && listEquals(runs, other.runs);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final palette = ansiColors(ws);
    final plain = runs.isEmpty ? text.length : runs.first.at;
    return Text.rich(
      TextSpan(
        style: monoStyle(context, color: ws.textMuted),
        children: [
          if (plain > 0 || runs.isEmpty)
            TextSpan(text: text.substring(0, plain)),
          for (final (index, run) in runs.indexed)
            TextSpan(
              text: text.substring(
                run.at,
                index + 1 < runs.length ? runs[index + 1].at : text.length,
              ),
              style: _styleOf(run.pen, ws, palette),
            ),
        ],
      ),
    );
  }
}

TextStyle _styleOf(_Pen pen, WsPalette ws, List<Color> palette) {
  Color? color(int? code) => switch (code) {
    null => null,
    < 16 => palette[code],
    _ => Color(code),
  };
  var front = color(pen.foreground);
  var back = color(pen.background);
  if (pen.inverse) (front, back) = (back, front ?? ws.textMuted);
  if (back != null && (front == null || _contrast(front, back) < 3)) {
    front = back.computeLuminance() > 0.3
        ? const Color(0xFF1F2328)
        : const Color(0xFFFFFFFF);
  }
  return TextStyle(
    color: pen.dim ? (front ?? ws.textMuted).withValues(alpha: 0.65) : front,
    backgroundColor: back,
    fontWeight: pen.bold ? FontWeight.w600 : null,
    fontStyle: pen.italic ? FontStyle.italic : null,
    decoration: pen.underline || pen.strike
        ? TextDecoration.combine([
            if (pen.underline) TextDecoration.underline,
            if (pen.strike) TextDecoration.lineThrough,
          ])
        : null,
  );
}

double _contrast(Color one, Color other) {
  final (a, b) = (one.computeLuminance(), other.computeLuminance());
  return (math.max(a, b) + 0.05) / (math.min(a, b) + 0.05);
}
