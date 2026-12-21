import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/capabilities.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/formula_text.dart' show chipMark;
import '../workspace/paste.dart' show writeClipboard;
import 'sync_report.dart' show listed;

enum ValueSection { env, headers }

const _sections = {'env': ValueSection.env, 'headers': ValueSection.headers};

class ValueSlot {
  const ValueSlot({
    required this.section,
    required this.key,
    required this.keyStart,
    required this.start,
    required this.end,
  });

  final ValueSection section;
  final String key;
  final int keyStart;
  final int start;
  final int end;
}

class _Frame {
  _Frame({required this.object, this.section});

  final bool object;
  final ValueSection? section;
  String key = '';
  int keyStart = -1;
  bool afterColon = false;
}

bool _space(String char) => char == ' ' || char == '\t' || char == '\r';

bool _stops(String char) => _space(char) || '\n{}[]:,"'.contains(char);

int _stringEnd(String text, int at) {
  var end = at + 1;
  while (end < text.length) {
    final char = text[end];
    if (char == '\n') return end;
    end += char == '\\' ? 2 : 1;
    if (char == '"') return end;
  }
  return text.length;
}

int _wordEnd(String text, int at) {
  var end = at + 1;
  while (end < text.length && !_stops(text[end])) {
    end++;
  }
  return end;
}

int _nestedEnd(String text, int at) {
  var depth = 0;
  var end = at;
  while (end < text.length) {
    final char = text[end];
    if (char == '"') {
      end = _stringEnd(text, end);
      continue;
    }
    if (char == '{' || char == '[') depth++;
    if (char == '}' || char == ']') depth--;
    end++;
    if (depth == 0) return end;
  }
  final line = text.indexOf('\n', at);
  return line < 0 ? text.length : line;
}

int jsonEnd(String text, int at) => switch (text[at]) {
  '{' || '[' => _nestedEnd(text, at),
  '"' => _stringEnd(text, at),
  _ => _wordEnd(text, at),
};

List<ValueSlot> valueSlots(String text) {
  final slots = <ValueSlot>[];
  final stack = <_Frame>[];
  var at = 0;
  while (at < text.length) {
    final char = text[at];
    if (_space(char) || char == '\n') {
      at++;
      continue;
    }
    final frame = stack.lastOrNull;
    final value = frame != null && frame.object && frame.afterColon;
    if (value && frame.section != null && !'}]:,'.contains(char)) {
      final end = jsonEnd(text, at);
      slots.add(
        ValueSlot(
          section: frame.section!,
          key: frame.key,
          keyStart: frame.keyStart < 0 ? at : frame.keyStart,
          start: at,
          end: end,
        ),
      );
      at = end;
      continue;
    }
    switch (char) {
      case '{' || '[':
        stack.add(
          _Frame(
            object: char == '{',
            section: char == '{' && value && stack.length == 1
                ? _sections[frame.key]
                : null,
          ),
        );
        at++;
      case '}' || ']':
        if (stack.isNotEmpty) stack.removeLast();
        stack.lastOrNull?.afterColon = false;
        at++;
      case ':':
        frame?.afterColon = true;
        at++;
      case ',':
        frame
          ?..afterColon = false
          ..key = ''
          ..keyStart = -1;
        at++;
      case '"':
        final end = _stringEnd(text, at);
        if (frame != null && frame.object && !frame.afterColon) {
          frame
            ..key = text
                .substring(
                  at + 1,
                  end - (end - 1 > at && text[end - 1] == '"' ? 1 : 0),
                )
                .replaceAll(r'\"', '"')
            ..keyStart = at;
        }
        at = end;
      default:
        at = _wordEnd(text, at);
    }
  }
  return slots;
}

String _replaceSlots(String text, String by) {
  var result = text;
  for (final slot in valueSlots(text).reversed) {
    result = result.replaceRange(slot.start, slot.end, by);
  }
  return result;
}

String displayOf(String stored) => _replaceSlots(stored, chipMark);

String storedOf(String shown) => _replaceSlots(shown, 'null');

int _moved(int offset, int start, int end, int length) => offset >= end
    ? offset - (end - start) + length
    : offset > start
    ? start + length
    : offset;

String keptNotice(int count) => count == 1
    ? 'Liquid kept 1 value out of the Workspace. Set it on each agent host.'
    : 'Liquid kept $count values out of the Workspace. '
          'Set them on each agent host.';

class ValueChipFormatter extends TextInputFormatter {
  ValueChipFormatter({required this.onKept});

  final void Function(int count) onKept;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    var text = newValue.text;
    var selection = newValue.selection;
    var kept = 0;
    for (final slot in valueSlots(text).reversed) {
      final shown = text.substring(slot.start, slot.end);
      if (shown == chipMark) continue;
      if (shown != 'null') kept++;
      text = text.replaceRange(slot.start, slot.end, chipMark);
      selection = selection.copyWith(
        baseOffset: _moved(selection.baseOffset, slot.start, slot.end, 1),
        extentOffset: _moved(selection.extentOffset, slot.start, slot.end, 1),
      );
    }
    if (kept > 0) {
      onKept(kept);
    } else if (_typedColon(oldValue, newValue) case final colon?) {
      final chipped = text.replaceRange(colon + 1, colon + 1, ' $chipMark');
      if (valueSlots(chipped).any((slot) => slot.start == colon + 2)) {
        return TextEditingValue(
          text: chipped,
          selection: TextSelection.collapsed(offset: colon + 3),
        );
      }
    }
    if (text == newValue.text) return newValue;
    return TextEditingValue(text: text, selection: selection);
  }

  int? _typedColon(TextEditingValue before, TextEditingValue after) {
    final at = before.selection.baseOffset;
    if (!before.selection.isCollapsed ||
        at < 0 ||
        after.text.length != before.text.length + 1 ||
        after.text != before.text.replaceRange(at, at, ':')) {
      return null;
    }
    var next = at + 1;
    while (next < after.text.length && _space(after.text[next])) {
      next++;
    }
    return next == after.text.length || '\n,}'.contains(after.text[next])
        ? at
        : null;
  }
}

ValueSlot? chipBefore(String text, int caret) =>
    valueSlots(text)
        .where((slot) => slot.end == caret && slot.end - slot.start == 1)
        .firstOrNull;

ValueSlot? chipAfter(String text, int caret) =>
    valueSlots(text)
        .where((slot) => slot.start == caret && slot.end - slot.start == 1)
        .firstOrNull;

TextEditingValue? removeEntry(TextEditingValue value) {
  final TextEditingValue(:text, :selection) = value;
  final slot = valueSlots(text)
      .where(
        (slot) => slot.keyStart == selection.start && slot.end == selection.end,
      )
      .firstOrNull;
  if (slot == null) return null;
  var from = slot.keyStart;
  var to = slot.end;
  var after = to;
  while (after < text.length && _space(text[after])) {
    after++;
  }
  if (after < text.length && text[after] == ',') {
    to = after + 1;
  } else {
    var before = from;
    while (before > 0 &&
        (_space(text[before - 1]) || text[before - 1] == '\n')) {
      before--;
    }
    if (before > 0 && text[before - 1] == ',') from = before - 1;
  }
  final lineStart = from == 0 ? 0 : text.lastIndexOf('\n', from - 1) + 1;
  final lineEnd = text.indexOf('\n', to);
  if (text.substring(lineStart, from).trim().isEmpty &&
      text.substring(to, lineEnd < 0 ? text.length : lineEnd).trim().isEmpty &&
      lineEnd >= 0) {
    from = lineStart;
    to = lineEnd + 1;
  }
  return TextEditingValue(
    text: text.replaceRange(from, to, ''),
    selection: TextSelection.collapsed(offset: from),
  );
}

class HostValueKeys {
  const HostValueKeys(this.host, this.values);

  final String host;
  final List<BridgeValueKeys> values;
}

class ChipStatus {
  const ChipStatus({
    required this.label,
    required this.tooltip,
    required this.semantics,
    this.warning = false,
    this.notSet = false,
    this.unset = const [],
  });

  final String label;
  final String tooltip;
  final String semantics;
  final bool warning;
  final bool notSet;
  final List<String> unset;

  bool get opens => notSet || unset.isNotEmpty;
}

ChipStatus chipStatus(
  List<HostValueKeys> hosts, {
  required String server,
  required ValueSection section,
  required String key,
}) {
  final set = <String>[];
  final unset = <String>[];
  for (final host in hosts) {
    final has = host.values.any(
      (keys) =>
          keys.server == server &&
          (section == ValueSection.env ? keys.env : keys.headers).contains(key),
    );
    (has ? set : unset).add(host.host);
  }
  if (set.isEmpty) {
    return const ChipStatus(
      label: 'not set',
      tooltip: 'No agent host has a value',
      semantics: 'value not set on any agent host',
      warning: true,
      notSet: true,
    );
  }
  if (unset.isEmpty) {
    return ChipStatus(
      label: 'on host',
      tooltip: 'Set on ${listed(set)}',
      semantics: 'value on host, set on ${listed(set)}',
    );
  }
  final count = '${set.length} of ${hosts.length}';
  return ChipStatus(
    label: 'on $count hosts',
    tooltip: 'Set on ${listed(set)} · not set on ${listed(unset)}',
    semantics: 'value on $count agent hosts, not set on ${listed(unset)}',
    warning: true,
    unset: unset,
  );
}

final _plain = RegExp(r'^[A-Za-z0-9_.\-]+$');

String _quoted(String word) =>
    _plain.hasMatch(word) ? word : "'${word.replaceAll("'", r"'\''")}'";

String setCommand(String server, ValueSection section, String key) =>
    'meta config mcp '
    '${section == ValueSection.env ? 'set-env' : 'set-header'} '
    '${_quoted(server)} ${_quoted(key)}';

class ValueChip extends StatefulWidget {
  const ValueChip({
    super.key,
    required this.status,
    required this.server,
    required this.slot,
  });

  final ChipStatus status;
  final String server;
  final ValueSlot slot;

  @override
  State<ValueChip> createState() => ValueChipState();
}

class ValueChipState extends State<ValueChip> {
  final _popup = OverlayPortalController();
  final _tooltip = GlobalKey<TooltipState>();
  final _copy = FocusNode(debugLabel: 'Copy command');
  FocusNode? _back;

  @override
  void dispose() {
    _copy.dispose();
    super.dispose();
  }

  void open() {
    if (!widget.status.opens) {
      _tooltip.currentState?.ensureTooltipVisible();
      return;
    }
    _back = FocusManager.instance.primaryFocus;
    setState(_popup.show);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _copy.requestFocus();
    });
  }

  void _close() {
    if (!_popup.isShowing) return;
    setState(_popup.hide);
    _back?.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final ChipStatus(:label, :warning, :notSet, :unset, :semantics, :tooltip) =
        widget.status;
    final color = warning ? ws.warning : ws.textMuted;
    final chip = Container(
      height: 20,
      margin: const EdgeInsets.symmetric(horizontal: 1),
      padding: const EdgeInsets.symmetric(horizontal: 6),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        border: Border.all(color: warning ? ws.warningBorder : ws.border),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 4,
        children: [
          Icon(LucideIcons.server, size: 12, color: color),
          Text(
            label,
            style: TextStyle(
              fontSize: WsMetrics.fsSmall,
              height: 20 / WsMetrics.fsSmall,
              fontWeight: warning ? WsMetrics.fwSemibold : null,
              color: color,
              fontFamily: WsMetrics.fontUi.first,
            ),
          ),
        ],
      ),
    );
    if (!widget.status.opens) {
      return Tooltip(
        key: _tooltip,
        message: tooltip,
        child: Semantics(
          container: true,
          label: semantics,
          excludeSemantics: true,
          child: chip,
        ),
      );
    }
    return AnchoredMenu(
      controller: _popup,
      onTapOutside: (_) => _close(),
      menu: (context) => CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _close},
        child: NotSetPopup(
          keyName: widget.slot.key,
          lacking: notSet ? null : listed(unset),
          command: setCommand(
            widget.server,
            widget.slot.section,
            widget.slot.key,
          ),
          copyFocus: _copy,
        ),
      ),
      child: Semantics(
        container: true,
        button: true,
        label: semantics,
        excludeSemantics: true,
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          child: GestureDetector(
            key: Key('value chip ${widget.slot.key}'),
            onTap: open,
            child: notSet ? chip : Tooltip(message: tooltip, child: chip),
          ),
        ),
      ),
    );
  }
}

class NotSetPopup extends StatelessWidget {
  const NotSetPopup({
    super.key,
    required this.keyName,
    required this.command,
    this.lacking,
    this.set = false,
    this.copyFocus,
  });

  final String keyName;
  final String command;
  final String? lacking;
  final bool set;
  final FocusNode? copyFocus;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title = set
        ? 'Change $keyName'
        : '$keyName has no value on ${lacking ?? 'any agent host'}';
    return Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: switch (lacking) {
        _ when set => title,
        final hosts? => '$keyName is not set on $hosts',
        null => '$keyName is not set',
      },
      child: FloatingPanel(
        key: const Key('not set popup'),
        width: 440,
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: WsMetrics.space2,
          children: [
            Row(
              spacing: WsMetrics.space2,
              children: [
                Icon(
                  LucideIcons.server,
                  size: WsMetrics.iconSm,
                  color: set ? ws.textMuted : ws.warning,
                ),
                Expanded(
                  child: Text(
                    title,
                    style: TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      fontWeight: WsMetrics.fwSemibold,
                      color: ws.text,
                    ),
                  ),
                ),
              ],
            ),
            Text(
              'Run this on each agent host and type the value. '
              'Liquid and the Workspace never see it.',
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                color: ws.textMuted,
              ),
            ),
            Container(
              padding: const EdgeInsetsDirectional.only(
                start: WsMetrics.space3,
                end: WsMetrics.space1,
              ),
              decoration: BoxDecoration(
                color: ws.recess,
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                border: Border.all(color: ws.border),
              ),
              child: Row(
                children: [
                  Expanded(
                    child: SelectableText(
                      command,
                      key: const Key('set command'),
                      style: monoStyle(
                        context,
                      ).copyWith(fontSize: WsMetrics.fsSmall, color: ws.text),
                    ),
                  ),
                  GhostButton(
                    key: const Key('copy command'),
                    label: 'Copy',
                    focusNode: copyFocus,
                    onPressed: () => unawaited(_copy(context)),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _copy(BuildContext context) async {
    final view = View.of(context);
    final direction = Directionality.of(context);
    await writeClipboard(command);
    await SemanticsService.sendAnnouncement(view, 'Command copied', direction);
  }
}
