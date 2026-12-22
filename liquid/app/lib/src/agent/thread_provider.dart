import 'package:flutter/material.dart';

import '../rust/api/host_notices.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'provider_mark.dart';

const _earlierShown = 2;

BridgeProviderLabel? _labelOf(
  SessionState state,
  HostThread listed,
  String? instance,
) {
  for (final label
      in state.hostNotices.providers.value[listed.address] ??
          const <BridgeProviderLabel>[]) {
    if (label.instance == instance) return label;
  }
  return null;
}

List<String> threadProviderLines(SessionState state, HostThread listed) {
  final BridgeThreadSummary(:provider, :model, :earlierProviders) =
      listed.thread;
  final label = _labelOf(state, listed, provider);
  final modelName =
      label?.models.where((known) => known.id == model).firstOrNull?.name ??
      model;
  return [
    if (label != null && modelName != null)
      label.toldApart ? '$modelName · ${label.name}' : modelName,
    if (earlierProviders.isNotEmpty)
      'Handed off from ${[for (final earlier in earlierProviders) _labelOf(state, listed, earlier)?.name ?? earlier].join(', ')}',
  ];
}

class ThreadProviderMarks extends StatelessWidget {
  const ThreadProviderMarks({
    super.key,
    required this.state,
    required this.listed,
  });

  final SessionState state;
  final HostThread listed;

  @override
  Widget build(BuildContext context) {
    final thread = listed.thread;
    final current = _labelOf(state, listed, thread.provider);
    if (current == null) return const SizedBox.shrink();
    final all = thread.earlierProviders;
    final earlier = [
      for (final instance in all.skip(
        all.length > _earlierShown ? all.length - _earlierShown : 0,
      ))
        ?_labelOf(state, listed, instance),
    ];
    Widget mark(BridgeProviderLabel label, double opacity) => Opacity(
      opacity: opacity,
      child: ProviderMark(
        instance: label.driver,
        name: label.name,
        size: WsMetrics.iconSm,
      ),
    );
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space1,
      children: [
        for (final label in earlier) mark(label, 0.35),
        mark(current, 0.7),
        if (current.toldApart)
          ExcludeSemantics(
            child: Text(
              providerInitials(current.name),
              style: smallStyle(context.ws.textFaint),
            ),
          ),
      ],
    );
  }
}
