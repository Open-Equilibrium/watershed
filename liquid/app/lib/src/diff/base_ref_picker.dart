import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import 'found_refs.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../search_menu.dart';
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

class const BaseRefPicker({
  super.key,
  required final String head,
  required final String base,
  required final String? chosen,
  required final ReadRefs loadRefs,
  required final ValueChanged<String?> onChoose,
}) extends StatelessWidget {
  Future<void> _pick(BuildContext context) async {
    final picked = await searchDialog<({String? ref})>(context, (choose) {
      void take(String? ref) => choose((ref: ref));
      return SearchMenu(
        key: const Key('base ref picker'),
        searchKey: const Key('base ref search'),
        hint: 'Search refs…',
        failed: (error) => 'Could not list the refs: $error',
        find: (typed) => .later(
          () => foundRefs(
            loadRefs,
            typed,
            (all, more) => Found(
              [
                for (final choice in baseRefChoices(all.refs))
                  _row(choice, take),
              ],
              first: [
                if (typed.trim().isEmpty)
                  MenuRow(
                    label: 'Automatic',
                    checked: chosen == null,
                    onTap: () => take(null),
                  ),
              ],
              more: more,
            ),
          ),
        ),
      );
    });
    if (picked != null) onChoose(picked.ref);
  }

  MenuRow _row(BaseRefChoice choice, ValueChanged<String?> take) {
    final (:label, :local, :remote) = choice;
    final onRemote = remote != null && remote.name == chosen;
    return MenuRow(
      label: label,
      detail: local == null ? 'remote only' : null,
      checked: onRemote || local != null && local.name == chosen,
      trailing: local == null || remote == null
          ? null
          : Semantics(
              label: 'Use remote version of $label',
              child: SizedBox(
                height: 20,
                child: FittedBox(
                  child: Switch(
                    value: onRemote,
                    onChanged: (on) => take(on ? remote.name : local.name),
                  ),
                ),
              ),
            ),
      onTap: () => take(onRemote ? chosen : (local ?? remote)!.name),
    );
  }

  @override
  Widget build(BuildContext context) {
    final muted = smallStyle(context.ws.textMuted);
    return Row(
      mainAxisSize: .min,
      children: [
        if (head.isNotEmpty) ...[
          Flexible(
            child: Text(head, maxLines: 1, overflow: .ellipsis, style: muted),
          ),
          const SizedBox(width: WsMetrics.space2),
        ],
        Text('vs', style: muted),
        const SizedBox(width: WsMetrics.space2),
        Flexible(
          child: Tooltip(
            message: 'Change the base to compare with',
            child: TapButton(
              onTap: () => unawaited(_pick(context)),
              child: MenuTrigger(base),
            ),
          ),
        ),
      ],
    );
  }
}
