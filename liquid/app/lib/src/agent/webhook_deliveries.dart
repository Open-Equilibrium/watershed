import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/scheduled_tasks.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String deliveryLabel(BridgeWebhookDelivery delivery) =>
    switch (delivery.outcome) {
      'accepted' => delivery.pending ? 'Opened window' : 'Ran',
      'dispatch_failed' => 'Run failed',
      'duplicate' => 'Duplicate',
      'coalesced' => 'Coalesced',
      'filtered' => 'Filtered',
      'rejected_signature' => 'Bad signature',
      'disabled' => 'Task paused',
      'rate_limited' => 'Rate limited',
      'expired' => 'Too old',
      final newer => newer.replaceAll('_', ' '),
    };

Color _color(WsPalette ws, BridgeWebhookDelivery delivery) =>
    switch (delivery.outcome) {
      'accepted' => delivery.pending ? ws.warning : ws.success,
      'dispatch_failed' || 'rejected_signature' => ws.danger,
      'duplicate' ||
      'coalesced' ||
      'disabled' ||
      'rate_limited' ||
      'expired' => ws.warning,
      _ => ws.textMuted,
    };

class WebhookDeliveriesDialog extends StatefulWidget {
  const WebhookDeliveriesDialog({
    super.key,
    required this.host,
    required this.task,
    required this.title,
  });

  final HostBackend host;
  final String task;
  final String title;

  @override
  State<WebhookDeliveriesDialog> createState() =>
      _WebhookDeliveriesDialogState();
}

class _WebhookDeliveriesDialogState extends State<WebhookDeliveriesDialog> {
  late var _listed = widget.host.taskDeliveries(widget.task);
  Future<BridgeWebhookRequest>? _opened;

  void _refresh() => setState(() {
    _listed = widget.host.taskDeliveries(widget.task)..ignore();
  });

  void _open(BridgeWebhookDelivery delivery) => setState(() {
    _opened = widget.host.taskRequest(widget.task, delivery.id)..ignore();
  });

  @override
  Widget build(BuildContext context) {
    final opened = _opened;
    return ActionDialog(
      title: 'Deliveries · ${widget.title}',
      dismiss: 'Done',
      actions: [
        if (opened == null)
          SecondaryButton(label: 'Refresh', onPressed: _refresh)
        else
          SecondaryButton(
            label: 'Back',
            onPressed: () => setState(() => _opened = null),
          ),
      ],
      children: [
        if (opened == null) ...[
          Text(
            'Recent requests to this task’s webhook URL.',
            style: DangerDialog.text(context),
          ),
          _shown(_listed, 'Loading deliveries…', _list),
        ] else
          _shown(opened, 'Loading delivery…', _request),
      ],
    );
  }

  Widget _shown<T>(
    Future<T> read,
    String loading,
    Widget Function(T read) build,
  ) => FutureBuilder<T>(
    future: read,
    builder: (context, read) => read.connectionState != ConnectionState.done
        ? Text(loading, style: _muted)
        : read.hasError
        ? WarningNotice(messageOf(read.error!), danger: true)
        : build(read.data as T),
  );

  TextStyle get _muted => compactStyle(context.ws.textMuted);

  Widget _list(List<BridgeWebhookDelivery> deliveries) => deliveries.isEmpty
      ? Text('No requests yet.', style: _muted)
      : Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final delivery in deliveries)
              InkWell(
                key: ValueKey(delivery.id),
                onTap: () => _open(delivery),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    vertical: WsMetrics.space2,
                  ),
                  child: _summary(delivery, [
                    if (delivery.outcome == 'filtered') ?delivery.error,
                    if (delivery.missing.length case final count when count > 0)
                      plural(count, 'empty placeholder'),
                  ]),
                ),
              ),
          ],
        );

  Widget _summary(BridgeWebhookDelivery delivery, List<String> more) => Wrap(
    spacing: WsMetrics.space3,
    children: [
      Text(
        deliveryLabel(delivery),
        style: compactStyle(_color(context.ws, delivery)),
      ),
      Text(delivery.method, style: compactStyle(context.ws.text)),
      if (delivery.receivedMs case final at?)
        Text(formatAgo(at, DateTime.now()), style: _muted),
      for (final text in more) Text(text, style: _muted),
    ],
  );

  Widget _request(BridgeWebhookRequest request) {
    final delivery = request.delivery;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space4,
      children: [
        _summary(delivery, [
          if (delivery.signatureVerified) 'Signature verified',
        ]),
        if (delivery.error case final error?)
          Text(
            error,
            style: compactStyle(
              delivery.outcome == 'filtered'
                  ? context.ws.textMuted
                  : context.ws.danger,
            ),
          ),
        _block(
          delivery.pending ? 'Scheduled run' : 'Prompt sent to the agent',
          request.prompt ??
              (delivery.pending
                  ? 'Run scheduled when the window closes; no run started yet.'
                  : 'No run was started for this request.'),
        ),
        if (delivery.missing.isNotEmpty)
          Text(
            'Empty placeholders: ${delivery.missing.join(', ')}',
            style: _muted,
          ),
        _block(
          'Headers',
          [
            for (final header in request.headers)
              '${header.name}: ${header.value}',
          ].join('\n'),
        ),
        if (request.query.isNotEmpty) _block('Query', request.query),
        _block(
          request.truncated ? 'Body (truncated)' : 'Body',
          request.body.isEmpty ? '(empty)' : request.body,
        ),
      ],
    );
  }

  Widget _block(String title, String text) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space1,
    children: [
      Text(title, style: _muted),
      SelectableText(text, style: monoStyle(context)),
    ],
  );
}
