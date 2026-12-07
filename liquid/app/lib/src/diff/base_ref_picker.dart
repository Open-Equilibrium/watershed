import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// What the Changes scope compares the branch with, as T3 Code's diff panel shows it: the branch,
/// "vs", then a menu of Automatic (T3's own base) and the repository's branches.
class BaseRefPicker extends StatefulWidget {
  const BaseRefPicker({
    super.key,
    required this.head,
    required this.base,
    required this.chosen,
    required this.loadRefs,
    required this.onChoose,
  });

  final String head;

  /// The base in use: the chosen one, else the automatic base T3 resolved.
  final String base;

  /// The base the person picked; null means Automatic.
  final String? chosen;
  final Future<List<String>> Function() loadRefs;
  final ValueChanged<String?> onChoose;

  @override
  State<BaseRefPicker> createState() => _BaseRefPickerState();
}

class _BaseRefPickerState extends State<BaseRefPicker> {
  var _names = const <String>[];

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final names = await widget.loadRefs();
    if (mounted) setState(() => _names = names);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (widget.head.isNotEmpty) ...[
          Flexible(
            child: Text(
              widget.head,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: muted,
            ),
          ),
          const SizedBox(width: WsMetrics.space2),
        ],
        Text('vs', style: muted),
        const SizedBox(width: WsMetrics.space2),
        MenuButton<String?>(
          tooltip: 'Change the base to compare with',
          onSelected: widget.onChoose,
          entries: (choose) => [
            MenuRow(
              label: 'Automatic',
              checked: widget.chosen == null,
              onTap: () => choose(null),
            ),
            for (final name in _names)
              MenuRow(
                label: name,
                checked: name == widget.chosen,
                onTap: () => choose(name),
              ),
          ],
          child: Container(
            height: 28,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            decoration: BoxDecoration(
              border: Border.all(color: ws.borderStrong),
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    widget.base,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.labelMedium,
                  ),
                ),
                const SizedBox(width: WsMetrics.space2),
                Icon(LucideIcons.chevronDown, size: 13, color: ws.textFaint),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
