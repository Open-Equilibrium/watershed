import 'package:flutter/material.dart';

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
    this.onRun,
    required this.onError,
    required super.child,
  });

  final bool wrap;
  final ValueChanged<String>? onRun;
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
    required this.child,
  });

  final String code;
  final String language;
  final bool runnable;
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
            if ((scope?.onRun, command) case (final run?, final command?))
              LiquidIconButton(
                icon: LucideIcons.play,
                tooltip: 'Run in terminal',
                onPressed: () => run(command),
              ),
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
