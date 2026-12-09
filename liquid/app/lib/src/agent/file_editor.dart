import 'dart:async';

import 'package:flutter/material.dart';

import '../highlight.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/code_block.dart';

const _saveAfter = Duration(milliseconds: 500);

typedef FileWrite = ({bool written, String? disk});
const _gutter = 44.0;

class FileEditor extends StatefulWidget {
  const FileEditor({
    super.key,
    required this.path,
    required this.text,
    required this.line,
    required this.opens,
    required this.write,
    required this.unsaved,
    required this.register,
    required this.unregister,
  });

  final String path;
  final String text;
  final int? line;
  final int opens;
  final Future<FileWrite> Function(String text, String baseline) write;
  final ValueNotifier<bool> unsaved;
  final ValueChanged<VoidCallback> register;
  final ValueChanged<VoidCallback> unregister;

  @override
  State<FileEditor> createState() => _FileEditorState();
}

class _FileEditorState extends State<FileEditor> {
  late final _text = CodeText.fromValue(
    TextEditingValue(text: widget.text),
    () => languageOf(widget.path),
  );
  final _vertical = ScrollController();
  late String _saved = widget.text;
  late String _sent = widget.text;
  late String _seen = widget.text;
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _text.addListener(_changed);
    widget.register(_flush);
    _jumpLater();
  }

  @override
  void didUpdateWidget(FileEditor old) {
    super.didUpdateWidget(old);
    if (widget.opens != old.opens) _jumpLater();
  }

  void _jumpLater() {
    final line = widget.line;
    if (line != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _jump(line));
    }
  }

  @override
  void dispose() {
    _flush();
    widget.unregister(_flush);
    _text.dispose();
    _vertical.dispose();
    super.dispose();
  }

  void _jump(int line) {
    if (!mounted || !_vertical.hasClients) return;
    final offset = (line - 1) * WsMetrics.lhMono;
    _vertical.jumpTo(
      offset.clamp(0.0, _vertical.position.maxScrollExtent).toDouble(),
    );
  }

  void _changed() {
    if (_text.text == _seen) return;
    _seen = _text.text;
    widget.unsaved.value = _text.text != _saved;
    _timer?.cancel();
    _timer = Timer(_saveAfter, _flush);
  }

  void _flush() {
    _timer?.cancel();
    _timer = null;
    final text = _text.text;
    if (text == _sent) return;
    _sent = text;
    unawaited(
      widget.write(text, _saved).then((result) {
        if (result.written) {
          _saved = text;
        } else if (result.disk case final disk?) {
          _saved = disk;
          _sent = disk;
          if (mounted) {
            _seen = disk;
            _text.value = TextEditingValue(
              text: disk,
              selection: TextSelection.collapsed(
                offset: _text.selection.baseOffset.clamp(0, disk.length),
              ),
            );
          }
        } else if (_sent == text) {
          _sent = _saved;
        }
        if (mounted) widget.unsaved.value = _text.text != _saved;
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = monoStyle(context);
    return Scrollbar(
      controller: _vertical,
      child: SingleChildScrollView(
        controller: _vertical,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: _gutter,
              child: ListenableBuilder(
                listenable: _text,
                builder: (context, _) => Text(
                  [
                    for (
                      var line = 1;
                      line <= '\n'.allMatches(_text.text).length + 1;
                      line++
                    )
                      '$line',
                  ].join('\n'),
                  textAlign: TextAlign.right,
                  style: style.copyWith(color: ws.textFaint),
                ),
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: LayoutBuilder(
                builder: (context, box) => SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(minWidth: box.maxWidth),
                    child: IntrinsicWidth(
                      child: TextField(
                        key: const Key('file editor'),
                        controller: _text,
                        maxLines: null,
                        style: style,
                        strutStyle: StrutStyle.fromTextStyle(
                          style,
                          forceStrutHeight: true,
                        ),
                        decoration: const InputDecoration.collapsed(
                          hintText: '',
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
