import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_model.dart';
import '../diff/whitespace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'sync.dart';

List<String> _lines(String text) {
  final lines = text.split('\n');
  if (lines.length > 1 && lines.last.isEmpty) lines.removeLast();
  return text.isEmpty ? const [] : lines;
}

List<DiffLine> _textDiff(String ours, String theirs) {
  final all = matchedLines(
    [for (final line in _lines(ours)) DiffLine(DiffKind.removed, line)],
    [for (final line in _lines(theirs)) DiffLine(DiffKind.added, line)],
  );
  bool changed(int index) =>
      index >= 0 && index < all.length && all[index].kind != DiffKind.context;
  final shown = <DiffLine>[];
  var gap = false;
  for (final (index, line) in all.indexed) {
    if (changed(index) || changed(index - 1) || changed(index + 1)) {
      if (gap && shown.isNotEmpty) {
        shown.add(const DiffLine(DiffKind.hunk, '⋯'));
      }
      gap = false;
      shown.add(line);
    } else {
      gap = true;
    }
  }
  return shown;
}

List<DiffLine> compactDiff(Object? ours, Object? theirs) {
  if (ours is Map<String, String>? && theirs is Map<String, String>?) {
    if (ours != null || theirs != null) {
      return [
        for (final path in {...?ours?.keys, ...?theirs?.keys})
          if (ours?[path] != theirs?[path]) ...[
            DiffLine(DiffKind.hunk, path),
            ..._textDiff(ours?[path] ?? '', theirs?[path] ?? ''),
          ],
      ];
    }
  }
  return _textDiff(ours is String ? ours : '', theirs is String ? theirs : '');
}

class CompactDiff extends StatelessWidget {
  const CompactDiff({super.key, required this.lines, required this.host});

  final List<DiffLine> lines;
  final String host;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final legend = TextStyle(
      color: ws.textMuted,
      fontSize: WsMetrics.fsSmall,
      height: 1.5,
    );
    return Semantics(
      container: true,
      label: 'Differences, Workspace then $host',
      child: Container(
        margin: const EdgeInsets.only(top: WsMetrics.space2),
        clipBehavior: Clip.antiAlias,
        decoration: BoxDecoration(
          color: ws.recess,
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          border: Border.all(color: ws.border),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Container(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space1,
              ),
              decoration: BoxDecoration(
                border: Border(bottom: BorderSide(color: ws.border)),
              ),
              child: Row(
                spacing: WsMetrics.space4,
                children: [
                  Text('− Workspace', style: legend),
                  Text('+ $host', style: legend),
                ],
              ),
            ),
            for (final line in lines) _line(context, line),
          ],
        ),
      ),
    );
  }

  Widget _line(BuildContext context, DiffLine line) {
    final ws = context.ws;
    final (sign, fill) = switch (line.kind) {
      DiffKind.removed => ('−', ws.diffDel),
      DiffKind.added => ('+', ws.diffAdd),
      _ => (' ', null),
    };
    final style = monoStyle(context).copyWith(fontSize: WsMetrics.fsSmall);
    return Container(
      color: fill,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      child: Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: line.kind == DiffKind.hunk ? '' : '$sign ',
              style: TextStyle(
                fontWeight: fill == null ? null : FontWeight.w700,
                color: fill == null ? ws.textMuted : ws.text,
              ),
            ),
            TextSpan(
              text: line.text,
              style: line.kind == DiffKind.hunk
                  ? TextStyle(color: ws.textMuted)
                  : null,
            ),
          ],
        ),
        style: style,
        softWrap: false,
        overflow: TextOverflow.fade,
      ),
    );
  }
}

class PopupKey extends StatefulWidget {
  const PopupKey({
    super.key,
    required this.label,
    required this.onPressed,
    this.focusNode,
    this.semanticsLabel,
    this.primary = false,
  });

  final String label;
  final VoidCallback onPressed;
  final FocusNode? focusNode;
  final String? semanticsLabel;
  final bool primary;

  @override
  State<PopupKey> createState() => _PopupKeyState();
}

class _PopupKeyState extends State<PopupKey> {
  final _own = FocusNode();

  @override
  void dispose() {
    _own.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final focus = widget.focusNode ?? _own;
    return widget.primary
        ? PrimaryButton(
            label: widget.label,
            focusNode: focus,
            semanticsLabel: widget.semanticsLabel,
            onPressed: widget.onPressed,
          )
        : SecondaryButton(
            label: widget.label,
            focusNode: focus,
            semanticsLabel: widget.semanticsLabel,
            color: context.ws.text,
            onPressed: widget.onPressed,
          );
  }
}

class PopupTitle extends StatelessWidget {
  const PopupTitle(
    this.text, {
    super.key,
    required this.icon,
    required this.color,
  });

  final String text;
  final IconData icon;
  final Color color;

  @override
  Widget build(BuildContext context) => Row(
    spacing: WsMetrics.space2,
    children: [
      Icon(icon, size: WsMetrics.iconMd, color: color),
      Expanded(
        child: Text(
          text,
          style: TextStyle(
            color: context.ws.text,
            fontSize: WsMetrics.fsUi,
            fontWeight: WsMetrics.fwSemibold,
          ),
        ),
      ),
    ],
  );
}

TextStyle popupText(BuildContext context, {bool small = false}) => TextStyle(
  color: context.ws.textMuted,
  fontSize: small ? WsMetrics.fsSmall : WsMetrics.fsCompact,
);

class DiffersPopup extends StatelessWidget {
  const DiffersPopup({
    super.key,
    required this.item,
    required this.ours,
    required this.differs,
    required this.others,
    required this.first,
    required this.onTakeOver,
    required this.onOverwrite,
  });

  final String item;
  final Object? ours;
  final List<HostState> differs;
  final List<String> others;
  final FocusNode first;
  final void Function(HostState host) onTakeOver;
  final void Function(HostState host) onOverwrite;

  Object? _theirs(HostState host) =>
      hostVersion((host.state as Differs).report);

  @override
  Widget build(BuildContext context) {
    final warning = context.ws.warning;
    if (ours == null && differs.length == 1) {
      final host = differs.single;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          PopupTitle(
            '$item is only on ${host.name}',
            icon: LucideIcons.arrowLeftRight,
            color: warning,
          ),
          Text('The Workspace has no $item.', style: popupText(context)),
          _keys(host, remove: true, first: first),
          _note(
            context,
            'Take over adds it to the Workspace${others.isEmpty ? '' : ' and sends it to ${listed(others)}'}. Remove asks first, then deletes it on ${host.name}.',
          ),
        ],
      );
    }
    if (differs.length == 1) {
      final host = differs.single;
      final theirs = _theirs(host);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          PopupTitle(
            theirs == null
                ? '${host.name} no longer has $item'
                : '${host.name} has a different $item',
            icon: LucideIcons.arrowLeftRight,
            color: warning,
          ),
          Text(
            'Changed there since Liquid last wrote it.',
            style: popupText(context),
          ),
          CompactDiff(lines: compactDiff(ours, theirs), host: host.name),
          _keys(host, remove: false, first: first),
          _note(
            context,
            'Take over makes ${host.name}’s version the Workspace’s${others.isEmpty ? '' : ' and sends it to ${listed(others)}'}. Overwrite gives ${host.name} the Workspace’s version again.',
          ),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        PopupTitle(
          '${differs.length} agent hosts have a different $item',
          icon: LucideIcons.arrowLeftRight,
          color: warning,
        ),
        for (final (index, host) in differs.indexed)
          Semantics(
            container: true,
            explicitChildNodes: true,
            label: host.name,
            child: Container(
              margin: const EdgeInsets.only(top: WsMetrics.space3),
              padding: const EdgeInsets.only(top: WsMetrics.space2),
              decoration: BoxDecoration(
                border: Border(top: BorderSide(color: context.ws.border)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text.rich(
                    TextSpan(
                      children: [
                        TextSpan(
                          text: host.name,
                          style: TextStyle(
                            color: context.ws.text,
                            fontWeight: WsMetrics.fwSemibold,
                          ),
                        ),
                        const TextSpan(text: ' · changed there'),
                      ],
                    ),
                    style: popupText(context),
                  ),
                  CompactDiff(
                    lines: compactDiff(ours, _theirs(host)),
                    host: host.name,
                  ),
                  _keys(
                    host,
                    remove: ours == null,
                    first: index == 0 ? first : null,
                  ),
                ],
              ),
            ),
          ),
        _note(
          context,
          'Take over makes that host’s version the Workspace’s and sends it to the hosts that have the Workspace’s. Overwrite gives that host the Workspace’s version again.',
        ),
      ],
    );
  }

  Widget _keys(HostState host, {required bool remove, FocusNode? first}) =>
      Padding(
        padding: const EdgeInsets.only(top: WsMetrics.space2),
        child: Wrap(
          spacing: WsMetrics.space1,
          children: [
            PopupKey(
              label: 'Take over',
              semanticsLabel: 'Take over from ${host.name}',
              focusNode: first,
              onPressed: () => onTakeOver(host),
            ),
            PopupKey(
              label: remove
                  ? 'Remove from ${host.name}…'
                  : 'Overwrite ${host.name}…',
              onPressed: () => onOverwrite(host),
            ),
          ],
        ),
      );

  Widget _note(BuildContext context, String text) => Padding(
    padding: const EdgeInsets.only(top: WsMetrics.space2),
    child: Text(text, style: popupText(context, small: true)),
  );
}

class FailedPopup extends StatelessWidget {
  const FailedPopup({
    super.key,
    required this.item,
    required this.failed,
    required this.having,
    required this.first,
    required this.onRetry,
    required this.onAgentHosts,
  });

  final String item;
  final List<HostState> failed;
  final List<String> having;
  final FocusNode first;
  final void Function(HostState host) onRetry;
  final VoidCallback? onAgentHosts;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final (index, host) in failed.indexed)
          Padding(
            padding: EdgeInsets.only(top: index == 0 ? 0 : WsMetrics.space3),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                PopupTitle(
                  '${host.name} could not write $item',
                  icon: LucideIcons.circleX,
                  color: ws.danger,
                ),
                Text(
                  [
                    'Nothing changed there.',
                    if (having.isNotEmpty)
                      '${listed(having)} ${having.length == 1 ? 'has' : 'have'} it.',
                  ].join(' '),
                  style: popupText(context),
                ),
                if ((host.state as Failed).message case final message
                    when message.isNotEmpty)
                  Container(
                    width: double.infinity,
                    margin: const EdgeInsets.only(top: WsMetrics.space2),
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space2,
                      vertical: WsMetrics.space1,
                    ),
                    decoration: BoxDecoration(
                      color: ws.recess,
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
                      border: Border.all(color: ws.border),
                    ),
                    child: Text(
                      message,
                      style: monoStyle(context)
                          .copyWith(fontSize: WsMetrics.fsSmall),
                    ),
                  ),
                Padding(
                  padding: const EdgeInsets.only(top: WsMetrics.space2),
                  child: Wrap(
                    spacing: WsMetrics.space1,
                    children: [
                      PopupKey(
                        label: 'Retry',
                        primary: true,
                        focusNode: index == 0 ? first : null,
                        onPressed: () => onRetry(host),
                      ),
                      if (onAgentHosts case final open?)
                        PopupKey(label: 'Agent hosts', onPressed: open),
                    ],
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

Future<bool> confirmOverwrite(
  BuildContext context, {
  required String item,
  required String host,
  required List<DiffLine> lines,
  FocusNode? returnTo,
}) => _confirm(
  context,
  returnTo,
  (context) => DangerDialog(
    title: 'Overwrite $item on $host?',
    action: 'Overwrite $host',
    children: [
      Text(
        '$host’s change is not kept. It gets the Workspace’s version again:',
        style: DangerDialog.text(context),
      ),
      CompactDiff(lines: lines, host: host),
    ],
  ),
);

Future<bool> confirmRemove(
  BuildContext context, {
  required String item,
  required String host,
  FocusNode? returnTo,
}) => _confirm(
  context,
  returnTo,
  (context) => DangerDialog(
    title: 'Remove $item from $host?',
    action: 'Remove from $host',
    children: [
      Text(
        '$host’s Claude Code and Codex stop using it. The Workspace never had it, so History cannot bring it back.',
        style: DangerDialog.text(context),
      ),
    ],
  ),
);

Future<bool> _confirm(
  BuildContext context,
  FocusNode? returnTo,
  WidgetBuilder dialog,
) async {
  final confirmed = await showDialog<bool>(context: context, builder: dialog);
  if (returnTo != null && returnTo.context != null) returnTo.requestFocus();
  return confirmed ?? false;
}
