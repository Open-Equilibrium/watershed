import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../found_text.dart';
import '../rust/api/markdown.dart';
import '../rust/api/workspace.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'file_find.dart';

String? tickTask(String source, int task, bool done) {
  final markers = ChatMarkdown.tasks(source);
  final shown = ChatMarkdown.read(source).where(
    (item) =>
        item.kind == BridgePastedKind.paragraph &&
        (item.paragraph.style == BridgeTextStyle.todo ||
            item.paragraph.style == BridgeTextStyle.done),
  );
  if (shown.length != markers.length || task >= markers.length) return null;
  final at = markers[task] + 1;
  return source.replaceRange(at, at + 1, done ? 'x' : ' ');
}

class FileMarkdown extends StatefulWidget {
  const FileMarkdown({
    super.key,
    required this.text,
    required this.find,
    required this.onTask,
  });

  final String text;
  final FileFind find;
  final void Function(int task, bool done)? onTask;

  @override
  State<FileMarkdown> createState() => _FileMarkdownState();
}

class _FileMarkdownState extends State<FileMarkdown> {
  final _place = FoundPlace();
  late var _steps = widget.find.steps;

  @override
  void initState() {
    super.initState();
    widget.find.addListener(_found);
    afterBuild(_read);
  }

  @override
  void didUpdateWidget(FileMarkdown old) {
    super.didUpdateWidget(old);
    if (widget.text != old.text) afterBuild(_read);
  }

  @override
  void dispose() {
    widget.find.removeListener(_found);
    super.dispose();
  }

  void _read() => widget.find.read(chatMarkdownTexts(widget.text));

  void _found() {
    setState(() {});
    if (_steps == widget.find.steps) return;
    _steps = widget.find.steps;
    afterBuild(() {
      final found = _place.key.currentContext;
      if (found != null) {
        unawaited(Scrollable.ensureVisible(found, alignment: 0.4));
      }
    });
  }

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.all(WsMetrics.space3),
    child: FoundText(
      pattern: widget.find.pattern,
      active: widget.find.active,
      place: _place,
      child: MarkdownView(text: widget.text, chat: true, onTask: widget.onTask),
    ),
  );
}
