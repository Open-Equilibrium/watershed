import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/timeline.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'notice_box.dart';
import 'ticking.dart';

const _stopRetry = Duration(seconds: 10);
const _watch = 'pull-request-watch:';

String _noun(BridgeBackgroundKind kind) => switch (kind) {
  BridgeBackgroundKind.subagent => 'subagent',
  BridgeBackgroundKind.command => 'command',
  BridgeBackgroundKind.monitor => 'monitor',
  BridgeBackgroundKind.task => 'background task',
};

String _and(List<String> parts) => parts.length < 2
    ? parts.join()
    : '${parts.sublist(0, parts.length - 1).join(', ')} and ${parts.last}';

String backgroundTitle(List<BridgeBackgroundTask> tasks) {
  final waiting = tasks.any((task) => task.awaited);
  if (tasks case [final only]) {
    return switch (only.label) {
      final label? => '${waiting ? 'Waiting' : 'Running'} · $label',
      null => '${waiting ? 'Waiting on' : 'Running'} a ${_noun(only.kind)}',
    };
  }
  final counts = [
    for (final kind in BridgeBackgroundKind.values)
      if (tasks.where((task) => task.kind == kind).length case final count
          when count > 0)
        plural(count, _noun(kind)),
  ];
  return '${waiting ? 'Waiting on' : 'Running'} ${_and(counts)}';
}

String _labels(List<BridgeBackgroundTask> tasks) {
  final watches = [
    for (final task in tasks)
      if (task.id.startsWith(_watch)) task.id.substring(_watch.length),
  ];
  final numbers = {for (final watch in watches) '#${watch.split('#').last}'};
  final references = numbers.length == watches.length
      ? numbers.toList()
      : watches;
  var named = false;
  final labels = <String>[];
  for (final task in tasks) {
    if (watches.length > 1 && task.id.startsWith(_watch)) {
      if (!named) labels.add('Watching pull requests ${_and(references)}');
      named = true;
    } else {
      labels.add(task.label ?? _noun(task.kind));
    }
  }
  return labels.join(', ');
}

String? _detail(List<BridgeBackgroundTask> tasks) {
  if (tasks case [final only]) return only.progress;
  final newest = tasks.where((task) => task.progress != null).lastOrNull;
  return newest == null
      ? _labels(tasks)
      : '${newest.label ?? _noun(newest.kind)}: ${newest.progress}';
}

class BackgroundWork extends StatefulWidget {
  const BackgroundWork({super.key, required this.tasks, required this.onStop});

  final List<BridgeBackgroundTask> tasks;
  final Future<void> Function()? onStop;

  @override
  State<BackgroundWork> createState() => _BackgroundWorkState();
}

class _BackgroundWorkState extends State<BackgroundWork> {
  Timer? _retry;
  var _asked = const <String>{};

  @override
  void didUpdateWidget(BackgroundWork old) {
    super.didUpdateWidget(old);
    if (widget.tasks.every((task) => !_asked.contains(task.id))) {
      _asked = const {};
    }
  }

  @override
  void dispose() {
    _retry?.cancel();
    super.dispose();
  }

  void _stop(Future<void> Function() onStop) {
    setState(() => _asked = {for (final task in widget.tasks) task.id});
    _retry?.cancel();
    _retry = Timer(_stopRetry, () => setState(() => _asked = const {}));
    unawaited(onStop());
  }

  @override
  Widget build(BuildContext context) {
    final tasks = [...widget.tasks]
      ..sort((a, b) => a.kind.index.compareTo(b.kind.index));
    final forYou = [
      for (final task in tasks)
        if (task.needsYou) task,
    ];
    final others = [
      for (final task in tasks)
        if (!task.needsYou) task,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        if (forYou.isNotEmpty)
          NoticeBox(
            icon: LucideIcons.hand,
            title: 'Waiting on you',
            description: _labels(forYou),
            actions: _actions(forYou, stop: others.isEmpty),
          ),
        if (others.isNotEmpty)
          NoticeBox(
            icon:
                others.any((task) => task.kind == BridgeBackgroundKind.subagent)
                ? LucideIcons.circleDashed
                : LucideIcons.terminal,
            title: backgroundTitle(others),
            description: _detail(others),
            actions: _actions(others, stop: true),
          ),
      ],
    );
  }

  List<Widget> _actions(
    List<BridgeBackgroundTask> tasks, {
    required bool stop,
  }) => [
    if (tasks case [BridgeBackgroundTask(startedMs: final started?)])
      Ticking(
        builder: (context) => Text(
          formatWorkingDuration(
            DateTime.now().millisecondsSinceEpoch - started.toInt(),
          ),
          style: smallStyle(context.ws.textMuted),
        ),
      ),
    if (widget.onStop case final onStop? when stop)
      _asked.isEmpty
          ? GhostButton(label: 'Stop', onPressed: () => _stop(onStop))
          : Text('Stopping...', style: smallStyle(context.ws.textMuted)),
  ];
}
