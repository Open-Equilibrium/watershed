import 'package:flutter/material.dart';

import '../agent/diagram_picture.dart';
import '../controls.dart';
import '../copied.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'paste.dart' show writeClipboard;

class ChatCodeScope extends InheritedWidget {
  const ChatCodeScope({
    super.key,
    required this.wrap,
    required this.onRun,
    required this.onError,
    required super.child,
  });

  final bool wrap;
  final ValueChanged<String> onRun;
  final ValueChanged<String> onError;

  static ChatCodeScope? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ChatCodeScope>();

  @override
  bool updateShouldNotify(ChatCodeScope old) => wrap != old.wrap;
}

final _shell = RegExp(r'^(?:sh|bash|zsh|fish|shell|powershell|pwsh)$');
final _hidden = RegExp(r'[\p{Cc}\p{Cf}]', unicode: true);
final _fence = RegExp(r'(?:^|\n)[ \t>]*(?:`{3,}|~{3,})[ \t]*$');

bool endsInFence(String markdown) => _fence.hasMatch(markdown.trimRight());

String? shellCommand(String language, String code) {
  final command = code.trim();
  final runs =
      _shell.hasMatch(language) &&
      command.isNotEmpty &&
      !command.endsWith(r'\') &&
      !_hidden.hasMatch(code);
  return runs ? command : null;
}

class ChatCode extends StatefulWidget {
  const ChatCode({
    super.key,
    required this.code,
    required this.language,
    required this.runnable,
    this.toggle,
    required this.child,
  });

  final String code;
  final String language;
  final bool runnable;
  final Widget? toggle;
  final Widget child;

  @override
  State<ChatCode> createState() => _ChatCodeState();
}

class _ChatCodeState extends State<ChatCode> {
  bool? _chosen;

  @override
  Widget build(BuildContext context) {
    final scope = ChatCodeScope.of(context);
    final wrapped = _chosen ?? scope?.wrap ?? true;
    final command = widget.runnable
        ? shellCommand(widget.language, widget.code)
        : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                widget.language,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: smallStyle(context.ws.textMuted),
              ),
            ),
            LiquidIconButton(
              icon: LucideIcons.textWrap,
              tooltip: wrapped ? 'Disable line wrap' : 'Wrap lines',
              on: wrapped,
              onPressed: () => setState(() => _chosen = !wrapped),
            ),
            if (scope != null && command != null)
              LiquidIconButton(
                icon: LucideIcons.play,
                tooltip: 'Run in terminal',
                onPressed: () => scope.onRun(command),
              ),
            ?widget.toggle,
            CopyButton(
              label: 'Copy code',
              copy: () => writeClipboard(widget.code),
              onError: scope?.onError,
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space1),
        if (wrapped)
          widget.child
        else
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: widget.child,
          ),
      ],
    );
  }
}

class ChatDiagram extends StatefulWidget {
  const ChatDiagram({
    super.key,
    required this.source,
    required this.found,
    required this.framed,
    required this.child,
  });

  final String source;
  final bool found;
  final Widget Function(Widget code) framed;
  final Widget child;

  @override
  State<ChatDiagram> createState() => _ChatDiagramState();
}

class _ChatDiagramState extends State<ChatDiagram> {
  late var _code = widget.found;

  @override
  void didUpdateWidget(ChatDiagram old) {
    super.didUpdateWidget(old);
    if (widget.found && !old.found) _code = true;
  }

  @override
  Widget build(BuildContext context) {
    final toggle = LiquidIconButton(
      icon: _code ? LucideIcons.workflow : LucideIcons.code,
      tooltip: _code ? 'Show diagram' : 'Show code',
      onPressed: () => setState(() => _code = !_code),
    );
    if (_code) {
      return widget.framed(
        ChatCode(
          code: widget.source,
          language: 'mermaid',
          runnable: false,
          toggle: toggle,
          child: widget.child,
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: [
              toggle,
              CopyButton(
                label: 'Copy code',
                copy: () => writeClipboard(widget.source),
                onError: ChatCodeScope.of(context)?.onError,
              ),
            ],
          ),
          DiagramPicture(source: widget.source, code: widget.child),
        ],
      ),
    );
  }
}
