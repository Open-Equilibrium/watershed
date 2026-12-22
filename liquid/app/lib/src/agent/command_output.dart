import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../height_handle.dart';
import '../theme/theme.dart';

class CommandOutput extends StatefulWidget {
  const CommandOutput(this.text, {super.key, this.resizable = true});

  final String text;
  final bool resizable;

  @override
  State<CommandOutput> createState() => _CommandOutputState();
}

class _CommandOutputState extends State<CommandOutput> {
  static const _shown = 64 * 1024;
  static const _followed = 8.0;
  static const _least = 16.0;
  static const _usual = 320.0;
  static const _most = 640.0;

  final _scroll = ScrollController();
  final _box = GlobalKey();
  late String _tail;
  late bool _cut;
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
    if (old.text == widget.text) return;
    _read();
    _settle();
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _read() {
    final text = widget.text.trimRight();
    _cut = text.length > _shown;
    if (!_cut) {
      _tail = text;
      return;
    }
    final start = text.length - _shown;
    final line = text.indexOf('\n', start);
    _tail = text.substring(line < 0 ? start : line + 1);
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
    final muted = context.ws.textMuted;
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
                    if (_cut)
                      Text(
                        'Earlier output not shown',
                        style: smallStyle(muted)
                            .copyWith(fontStyle: FontStyle.italic),
                      ),
                    Text(_tail, style: monoStyle(context, color: muted)),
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
