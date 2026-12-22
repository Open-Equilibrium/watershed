import 'package:flutter/widgets.dart';

import '../format.dart';
import '../rust/api/events.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 't3_tools.dart';

const _maxThought = 2000;

final _doneSuffix = RegExp(r'\s+completed?\s*$', caseSensitive: false);
final _heading = RegExp(r'^\s*\*\*([^*\r\n]+)\*\*[ \t]*\r?(?:\n|$)');
final _link = RegExp(r'!?\[([^\]]*)\]\([^)\s]*\)');
final _lineStart = RegExp(
  r'^[ \t]*(?:#{1,6}|[-*+]|\d+\.)[ \t]+',
  multiLine: true,
);
final _bold = RegExp(r'\*\*(?=\S)([^\n]+?)(?<=\S)\*\*');
final _openBold = RegExp(r'(^|\s)\*\*(?=[\p{L}\p{N}`])', unicode: true);
final _emphasis = RegExp(r'(^|[^\w*])\*(?!\s)([^*\n]+)(?<!\s)\*(?![\w*])');
final _sentenceEnd = RegExp('[.?!]["\'”’)]?(?=\\s)|[。！？]["\'”’）」』]?');
final _blank = RegExp(r'\s+');

BridgeToolAction _action(ItemView item) =>
    item.facts.value.used?.action ??
    switch (item.kind) {
      BridgeItemKind.commandExecution => BridgeToolAction.command,
      BridgeItemKind.fileChange => BridgeToolAction.edit,
      _ => BridgeToolAction.other,
    };

bool _isEdit(ItemView item) => _action(item) == BridgeToolAction.edit;

T3Tool? _t3(ItemView item) {
  final used = item.facts.value.used;
  return t3Tool(used?.tool, used?.act);
}

String relativePath(String path, String? root) {
  final base = root?.replaceFirst(RegExp(r'/+$'), '');
  if (base == null || base.isEmpty || !path.startsWith('$base/')) return path;
  return path.substring(base.length + 1);
}

String capitalized(String text) =>
    text.isEmpty ? text : '${text[0].toUpperCase()}${text.substring(1)}';

String _lower(String text) =>
    text.isEmpty ? text : '${text[0].toLowerCase()}${text.substring(1)}';

String _filesLabel(BridgeToolUse used, StepStatus state, String? root) {
  final path = relativePath(used.files.first, root);
  if (used.files.length > 1) return '$path +${used.files.length - 1} more';
  final creates = switch (used.operation) {
    BridgeFileOperation.create => true,
    BridgeFileOperation.edit => false,
    null => null,
  };
  if (creates == null) return path;
  return switch (state) {
    StepStatus.running => '${creates ? 'Creating' : 'Editing'} $path',
    StepStatus.completed => '${creates ? 'Created' : 'Edited'} $path',
    StepStatus.failed => 'Failed to ${creates ? 'create' : 'edit'} $path',
    StepStatus.declined => 'Declined · $path',
    StepStatus.stopped => 'Stopped · $path',
  };
}

String _commandVerb(StepStatus state) => switch (state) {
  StepStatus.running => 'Running',
  StepStatus.completed => 'Ran',
  StepStatus.failed => 'Failed',
  StepStatus.declined => 'Declined',
  StepStatus.stopped => 'Stopped',
};

String _t3Label(T3Tool tool, StepStatus state) => switch (state) {
  StepStatus.running => '${tool.running} ${tool.detail}',
  StepStatus.completed => '${tool.done} ${tool.detail}',
  StepStatus.failed => 'Failed to ${tool.action.toLowerCase()} ${tool.detail}',
  StepStatus.declined =>
    'Declined to ${tool.action.toLowerCase()} ${tool.detail}',
  StepStatus.stopped => 'Stopped ${tool.running.toLowerCase()} ${tool.detail}',
};

String stepLabel(
  ItemView item, {
  String? root,
  bool live = false,
  bool active = false,
}) {
  final state = active && item.state == StepStatus.completed
      ? StepStatus.running
      : item.state;
  if (item.kind == BridgeItemKind.reasoning) {
    final thought = item.text.value.trim().replaceAll(_blank, ' ');
    if (thought.isNotEmpty) return thought;
    return state == StepStatus.running ? 'Thinking' : 'Thought';
  }
  if (_t3(item) case final tool?) return _t3Label(tool, state);
  final facts = item.facts.value;
  final used = facts.used;
  final target = facts.target?.trim() ?? '';
  if (item.kind == BridgeItemKind.commandExecution) {
    if (used?.label case final label?) {
      return item.state == StepStatus.completed
          ? label
          : '${_commandVerb(item.state)} · $label';
    }
    if (live || target.isEmpty) {
      return '${_commandVerb(state)} ${used?.program ?? 'command'}';
    }
    return target;
  }
  if (used == null) {
    final name = [facts.tool ?? '', target].where((s) => s.isNotEmpty);
    return name.isEmpty ? 'Tool' : capitalized(name.join(' '));
  }
  if (used.action == BridgeToolAction.read) {
    if (used.files.isEmpty) return 'Read file';
    final more = used.files.length - 1;
    final path = relativePath(used.files.first, root);
    return 'Read $path${more > 0 ? ' +$more more' : ''}';
  }
  if (_isEdit(item) && used.files.isNotEmpty) {
    return _filesLabel(used, item.state, root);
  }
  final label = used.label ?? used.tool ?? facts.tool ?? target;
  return capitalized(label.replaceFirst(_doneSuffix, '').trim());
}

String soleStepLabel(ItemView item, {String? root}) =>
    _isEdit(item) && item.facts.value.used?.operation == null
    ? summaryOf([item])
    : stepLabel(item, root: root);

String stateWord(StepStatus state) => switch (state) {
  StepStatus.failed => 'Failed',
  StepStatus.declined => 'Declined',
  StepStatus.stopped => 'Stopped',
  StepStatus.running || StepStatus.completed => '',
};

bool stepFailed(ItemView item) =>
    item.state == StepStatus.failed || item.state == StepStatus.declined;

IconData _t3Icon(T3Tool tool) => switch (tool.icon) {
  'pull-request' => LucideIcons.gitPullRequest,
  'browser' => LucideIcons.appWindow,
  'device' => LucideIcons.smartphone,
  _ => LucideIcons.wrench,
};

IconData _actionIcon(BridgeToolAction action) => switch (action) {
  BridgeToolAction.read => LucideIcons.eye,
  BridgeToolAction.edit => LucideIcons.squarePen,
  BridgeToolAction.command => LucideIcons.terminal,
  BridgeToolAction.webSearch => LucideIcons.globe,
  BridgeToolAction.fileSearch ||
  BridgeToolAction.codeSearch => LucideIcons.search,
  BridgeToolAction.other => LucideIcons.wrench,
};

IconData stepIcon(ItemView item) {
  if (item.kind == BridgeItemKind.reasoning) return LucideIcons.brain;
  if (_t3(item) case final tool?) return _t3Icon(tool);
  final used = item.facts.value.used;
  if (const {'js', 'cua_repl.js', 'node_repl.js'}.contains(used?.tool)) {
    return LucideIcons.code;
  }
  return _actionIcon(_action(item));
}

List<ItemView> _tools(List<ItemView> items) => [
  for (final item in items)
    if (item.kind != BridgeItemKind.reasoning) item,
];

IconData summaryIcon(List<ItemView> items) {
  final tools = _tools(items);
  if (tools.isEmpty) return LucideIcons.brain;
  final icons = {for (final item in tools) stepIcon(item)};
  if (icons.length > 1 || icons.single == LucideIcons.wrench) {
    return LucideIcons.hammer;
  }
  return icons.single;
}

String _times(String done, int count) => '$done ${plural(count, 'time')}';

int _fileCount(List<ItemView> items) {
  final files = <String>{};
  var without = 0;
  for (final item in items) {
    final touched = item.facts.value.used?.files ?? const [];
    touched.isEmpty ? without++ : files.addAll(touched);
  }
  return files.length + without;
}

typedef _Clause = ({int priority, int count, String label});

_Clause _clause(List<ItemView> items) {
  final count = items.length;
  if (_t3(items.first) case final tool?) {
    final done = items
        .where((item) => item.state == StepStatus.completed)
        .length;
    final said = done == 1 ? tool.one : tool.many;
    return (
      priority: tool.priority,
      count: count,
      label: done == 0
          ? 'Tried to ${tool.action.toLowerCase()} ${tool.detail}'
          : said.replaceFirst('#', '$done'),
    );
  }
  final (priority, label) = switch (_action(items.first)) {
    BridgeToolAction.command => (0, 'Ran ${plural(count, 'command')}'),
    BridgeToolAction.edit => (
      0,
      'Changed ${plural(_fileCount(items), 'file')}',
    ),
    BridgeToolAction.read => (1, 'Read ${plural(_fileCount(items), 'file')}'),
    BridgeToolAction.webSearch => (1, _times('Searched the web', count)),
    BridgeToolAction.fileSearch => (1, 'Searched files'),
    BridgeToolAction.codeSearch => (1, _times('Searched code', count)),
    BridgeToolAction.other => (2, 'Used ${plural(count, 'tool')}'),
  };
  return (priority: priority, count: count, label: label);
}

String _joined(List<String> parts) => switch (parts) {
  [] => '',
  [final only] => only,
  [final first, final second] => '$first and $second',
  _ => '${parts.sublist(0, parts.length - 1).join(', ')}, and ${parts.last}',
};

String summaryOf(List<ItemView> items) {
  final tools = _tools(items);
  if (tools.isEmpty) {
    return items.length == 1 ? 'Thought' : 'Thought (×${items.length})';
  }
  final groups = <Object, List<ItemView>>{};
  final sources = <String, bool>{};
  var sourced = 0;
  for (final item in tools) {
    final used = item.facts.value.used;
    final tool = _t3(item);
    final source = used?.source;
    if (source != null && tool == null) {
      sources[source] = used!.integration;
      sourced++;
      continue;
    }
    final key = tool?.many ?? _action(item);
    groups.putIfAbsent(key, () => []).add(item);
  }
  final clauses = [for (final group in groups.values) _clause(group)];
  final chosen = [
    for (final priority in const [0, 1, 2])
      for (final clause in clauses)
        if (clause.priority == priority) clause,
  ].take(2).toSet();
  final shown = [
    for (final clause in clauses)
      if (chosen.contains(clause)) clause,
  ];
  final names = _joined(sources.keys.toList());
  final rest =
      tools.length -
      sourced -
      shown.fold<int>(0, (sum, part) => sum + part.count);
  final labels = [
    if (sources.isNotEmpty)
      sources.values.every((integration) => integration)
          ? 'Used $names integration${sources.length == 1 ? '' : 's'}'
          : 'Used $names',
    for (final clause in shown) clause.label,
    if (rest > 0) 'Performed ${plural(rest, 'other action')}',
  ];
  return _joined([
    for (final (index, label) in labels.indexed)
      index == 0 ? label : _lower(label),
  ]);
}

String liveThought(String markdown) {
  final source = markdown.length > _maxThought
      ? markdown.substring(0, _maxThought)
      : markdown;
  final heading = _heading.firstMatch(source)?[1];
  final text = (heading ?? source)
      .replaceAllMapped(_link, (match) => match[1]!)
      .replaceAll(_lineStart, '')
      .replaceAllMapped(_bold, (match) => match[1]!)
      .replaceAllMapped(_openBold, (match) => match[1]!)
      .replaceAll(RegExp('`+|~~'), '')
      .replaceAllMapped(_emphasis, (match) => '${match[1]}${match[2]}')
      .replaceAll(_blank, ' ')
      .trim();
  if (heading != null) return text;
  final end = _sentenceEnd.firstMatch(text);
  return end == null ? text : text.substring(0, end.end);
}
