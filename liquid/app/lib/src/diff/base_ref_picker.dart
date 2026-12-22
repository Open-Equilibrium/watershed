import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'menu_trigger.dart';

typedef BaseRefChoice = ({String label, BridgeRef? local, BridgeRef? remote});

String _remoteBranch(BridgeRef ref) {
  final remote = ref.remote;
  return remote != null && ref.name.startsWith('$remote/')
      ? ref.name.substring(remote.length + 1)
      : ref.name;
}

List<BaseRefChoice> baseRefChoices(List<BridgeRef> refs) {
  final remotes = {
    for (final ref in refs)
      if (ref.remote != null) ref,
  };
  final paired = <BaseRefChoice>[];
  for (final local in refs.where((ref) => ref.remote == null)) {
    final matches = remotes.where((ref) => _remoteBranch(ref) == local.name);
    final remote =
        matches.where((ref) => ref.remote == 'origin').firstOrNull ??
        matches.firstOrNull;
    remotes.remove(remote);
    paired.add((label: local.shown, local: local, remote: remote));
  }
  return [
    ...paired,
    for (final remote in remotes)
      (label: remote.shown, local: null, remote: remote),
  ];
}

typedef _Chosen = ({String? ref});

class BaseRefPicker extends StatelessWidget {
  const BaseRefPicker({
    super.key,
    required this.head,
    required this.base,
    required this.chosen,
    required this.loadRefs,
    required this.onChoose,
  });

  final String head;
  final String base;
  final String? chosen;
  final Future<List<BridgeRef>> Function(String query) loadRefs;
  final ValueChanged<String?> onChoose;

  Future<void> _pick(BuildContext context) async {
    final picked = await showOwnedDialog<_Chosen>(
      context: context,
      barrierColor: Colors.transparent,
      builder: (_) => _BaseRefDialog(chosen: chosen, loadRefs: loadRefs),
    );
    if (picked != null) onChoose(picked.ref);
  }

  @override
  Widget build(BuildContext context) {
    final muted = smallStyle(context.ws.textMuted);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (head.isNotEmpty) ...[
          Flexible(
            child: Text(
              head,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: muted,
            ),
          ),
          const SizedBox(width: WsMetrics.space2),
        ],
        Text('vs', style: muted),
        const SizedBox(width: WsMetrics.space2),
        Flexible(
          child: Tooltip(
            message: 'Change the base to compare with',
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => unawaited(_pick(context)),
              child: MenuTrigger(base),
            ),
          ),
        ),
      ],
    );
  }
}

class _BaseRefDialog extends StatefulWidget {
  const _BaseRefDialog({required this.chosen, required this.loadRefs});

  final String? chosen;
  final Future<List<BridgeRef>> Function(String query) loadRefs;

  @override
  State<_BaseRefDialog> createState() => _BaseRefDialogState();
}

class _BaseRefDialogState extends State<_BaseRefDialog> {
  var _query = '';
  var _reads = 0;
  List<BaseRefChoice>? _choices;
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final refs = await widget.loadRefs(_query);
      if (!mounted || read != _reads) return;
      setState(() {
        _choices = baseRefChoices(refs);
        _problem = null;
      });
    } on Object catch (error) {
      if (!mounted || read != _reads) return;
      setState(() => _problem = 'Could not list the refs: $error');
    }
  }

  void _choose(String? ref) => Navigator.of(context).pop<_Chosen>((ref: ref));

  void _chooseRow(BaseRefChoice choice) => _choose(
    choice.remote != null && choice.remote!.name == widget.chosen
        ? widget.chosen
        : (choice.local ?? choice.remote)!.name,
  );

  Widget? _side(BuildContext context, BaseRefChoice choice) {
    final (label: _, :local, :remote) = choice;
    if (remote == null) return null;
    if (local == null) {
      return Tooltip(
        message: 'Remote only',
        child: Icon(
          LucideIcons.check,
          size: WsMetrics.iconSm,
          color: context.ws.textMuted,
          semanticLabel: 'Remote only',
        ),
      );
    }
    final used = widget.chosen == remote.name;
    return Semantics(
      label: 'Use remote version of ${choice.label}',
      child: SizedBox(
        height: 20,
        child: FittedBox(
          child: Switch(
            value: used,
            onChanged: (on) => _choose(on ? remote.name : local.name),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final automatic = _query.trim().isEmpty;
    final choices = _choices ?? const <BaseRefChoice>[];
    final note =
        _problem ??
        (_choices != null && choices.isEmpty ? 'No matching refs.' : null);
    return CallbackShortcuts(
      bindings: {escapeKey: () => Navigator.of(context).pop()},
      child: Dialog(
        key: const Key('base ref picker'),
        backgroundColor: ws.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360, maxHeight: 420),
          child: Padding(
            padding: const EdgeInsets.all(WsMetrics.space2),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    child: ChoiceList(
                      count: choices.length + (automatic ? 1 : 0),
                      headings: const {},
                      header: Padding(
                        padding: const EdgeInsets.only(
                          bottom: WsMetrics.space2,
                        ),
                        child: TextField(
                          autofocus: true,
                          onChanged: (text) {
                            setState(() => _query = text);
                            unawaited(_read());
                          },
                          style: const TextStyle(fontSize: WsMetrics.fsCompact),
                          decoration: const InputDecoration(
                            isDense: true,
                            hintText: 'Search refs…',
                          ),
                        ),
                      ),
                      onChoose: (index) {
                        final at = automatic ? index - 1 : index;
                        at < 0 ? _choose(null) : _chooseRow(choices[at]);
                      },
                      itemBuilder: (context, index, _) {
                        final at = automatic ? index - 1 : index;
                        final choice = at < 0 ? null : choices[at];
                        final held = choice == null
                            ? widget.chosen == null
                            : widget.chosen != null &&
                                  (choice.local?.name == widget.chosen ||
                                      choice.remote?.name == widget.chosen);
                        return Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: WsMetrics.space3,
                            vertical: WsMetrics.space2,
                          ),
                          child: Row(
                            spacing: WsMetrics.space3,
                            children: [
                              Expanded(
                                child: Text(
                                  choice?.label ?? 'Automatic',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: compactStyle(
                                    ws.text,
                                    held ? WsMetrics.fwSemibold : null,
                                  ),
                                ),
                              ),
                              if (choice != null) ?_side(context, choice),
                            ],
                          ),
                        );
                      },
                    ),
                  ),
                ),
                if (note != null)
                  Padding(
                    padding: const EdgeInsets.all(WsMetrics.space3),
                    child: Text(note, style: smallStyle(ws.textMuted)),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
