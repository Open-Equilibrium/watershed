import 'dart:async';

import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/details.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import 'fill_bar.dart';
import 'session_card_rows.dart';
import 'session_card_statistics.dart';

class MachineLoadSection extends StatefulWidget {
  const MachineLoadSection({
    super.key,
    required this.state,
    required this.divided,
  });

  static const every = Duration(seconds: 2);

  final SessionState state;
  final bool divided;

  @override
  State<MachineLoadSection> createState() => _MachineLoadSectionState();
}

class _MachineLoadSectionState extends State<MachineLoadSection> {
  BridgeHostResources? _load;
  Timer? _timer;
  bool _reading = false;
  bool _failing = false;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
    _timer = Timer.periodic(
      MachineLoadSection.every,
      (_) => unawaited(_read()),
    );
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _read() async {
    final session = widget.state.thread.session;
    if (session == null || _reading) return;
    _reading = true;
    try {
      final load = await session.hostResources();
      _failing = false;
      if (mounted) setState(() => _load = load);
    } on Object catch (error) {
      if (!_failing) {
        _failing = true;
        widget.state.notify(
          NoticeLevel.warning,
          'Could not read the machine load: $error',
        );
      }
    } finally {
      _reading = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final load = _load;
    if (load == null) return const SizedBox.shrink();
    final ws = context.ws;
    FillBar bar(double fraction) => FillBar(
      fraction: fraction.clamp(0.0, 1.0),
      track: ws.borderStrong,
      fill: ws.textFaint,
      mark: ws.textMuted,
    );
    final cpu = load.cpuUtilization;
    final used = load.totalMemoryBytes - load.availableMemoryBytes;
    final diskFree = load.diskFreeBytes;
    final diskTotal = load.diskTotalBytes;
    return CardSection(
      divided: widget.divided,
      children: [
        StatisticsRow(
          label: 'CPU',
          bar: cpu == null ? null : bar(cpu),
          value: Text(cpu == null ? 'Unavailable' : formatPercent(cpu)),
        ),
        StatisticsRow(
          label: 'Memory',
          bar: load.totalMemoryBytes > 0
              ? bar(used / load.totalMemoryBytes)
              : null,
          value: Text(
            '${formatBytes(used)} / ${formatBytes(load.totalMemoryBytes)}',
          ),
        ),
        if (diskFree != null && diskTotal != null && diskTotal > 0)
          StatisticsRow(
            label: 'Disk',
            bar: bar((diskTotal - diskFree) / diskTotal),
            value: Text('${formatBytes(diskFree)} free'),
          ),
      ],
    );
  }
}
