import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';

void announce(BuildContext context, String text) => unawaited(
  SemanticsService.sendAnnouncement(
    View.of(context),
    text,
    Directionality.of(context),
  ),
);

class const Told(
  final String text, {
  super.key,
  final bool live = true,
  final bool container = false,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<Told> createState() => _ToldState();
}

class _ToldState() extends State<Told> {
  @override
  void initState() {
    super.initState();
    _tell();
  }

  @override
  void didUpdateWidget(Told old) {
    super.didUpdateWidget(old);
    if (widget.text != old.text) _tell();
  }

  void _tell() {
    if (defaultTargetPlatform != .linux || widget.text.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) announce(context, widget.text);
    });
  }

  @override
  Widget build(BuildContext context) => Semantics(
    container: widget.container,
    liveRegion: widget.live,
    child: widget.child,
  );
}
