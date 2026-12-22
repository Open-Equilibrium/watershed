import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/scheduled_tasks.dart';
import '../settings/setting_menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/confirm_danger.dart';
import 'dialog_field.dart';

const defaultWebhookPrompt = 'Handle this webhook:\n{{body}}';

String webhookReach(String address) =>
    const {
      '127.0.0.1',
      'localhost',
      '::1',
    }.contains(Uri.tryParse(address)?.host)
    ? 'Only the computer of this agent host can call this address.'
    : 'Works wherever this agent host can be reached, for example over '
          'Tailscale or your own proxy.';

class WebhookAddress extends StatelessWidget {
  const WebhookAddress(this.address, {super.key, this.onRotate});

  final String address;
  final VoidCallback? onRotate;

  @override
  Widget build(BuildContext context) => DialogField(
    'URL',
    notes: [webhookReach(address)],
    child: Row(
      children: [
        Expanded(
          child: SelectableText(
            address,
            key: const Key('routine-webhook'),
            style: monoStyle(context),
          ),
        ),
        GhostButton(
          label: 'Copy',
          onPressed: () =>
              unawaited(Clipboard.setData(ClipboardData(text: address))),
        ),
        if (onRotate case final rotate?)
          GhostButton(label: 'Rotate…', onPressed: rotate),
      ],
    ),
  );
}

class SavedWebhookAddress extends StatefulWidget {
  const SavedWebhookAddress({
    super.key,
    required this.read,
    required this.rotate,
  });

  final Future<String> Function() read;
  final Future<String?> Function() rotate;

  @override
  State<SavedWebhookAddress> createState() => _SavedWebhookAddressState();
}

class _SavedWebhookAddressState extends State<SavedWebhookAddress> {
  late var _address = widget.read();

  Future<String> _renewed() async =>
      await widget.rotate() ?? await widget.read();

  Future<void> _rotate() async {
    final confirmed = await confirmDanger(
      context,
      title: 'Rotate this webhook URL?',
      action: 'Rotate',
      text: 'The current URL stops working.',
    );
    if (!confirmed || !mounted) return;
    setState(() {
      _address = _renewed()..ignore();
    });
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _address,
    builder: (context, read) => switch (read) {
      AsyncSnapshot(connectionState: ConnectionState.waiting) =>
        const LoadingRow(),
      AsyncSnapshot(:final error?) => WarningNotice(
        'Could not read the webhook URL: ${messageOf(error)}',
        danger: true,
      ),
      AsyncSnapshot(:final data?) => WebhookAddress(
        data,
        onRotate: () => unawaited(_rotate()),
      ),
      _ => const LoadingRow(),
    },
  );
}

const _tests = [
  (BridgeFilterTest.equals, 'equals'),
  (BridgeFilterTest.notEquals, 'does not equal'),
  (BridgeFilterTest.in_, 'is one of'),
  (BridgeFilterTest.startsWith, 'starts with'),
  (BridgeFilterTest.exists, 'exists'),
];

const _mostFilters = 16;

class _FilterRow {
  _FilterRow([this._saved]) : test = _saved?.test ?? BridgeFilterTest.equals {
    path.text = _saved?.path ?? '';
    value.text = _saved?.values.join(', ') ?? '';
    _shown = entered;
  }

  final BridgeWebhookFilter? _saved;
  late final String _shown;
  final path = TextEditingController();
  final value = TextEditingController();
  BridgeFilterTest test;

  String get entered => [
    path.text,
    test.name,
    if (test != BridgeFilterTest.exists) value.text,
  ].join('\n');

  BridgeWebhookFilter? get unchanged => entered == _shown ? _saved : null;

  void dispose() {
    path.dispose();
    value.dispose();
  }
}

class WebhookFilterDraft extends ChangeNotifier {
  WebhookFilterDraft(List<BridgeWebhookFilter> saved)
    : _rows = [for (final filter in saved) _FilterRow(filter)] {
    _shown = _entered;
  }

  final List<_FilterRow> _rows;
  late final List<String> _shown;

  List<String> get _entered => [for (final row in _rows) row.entered];

  bool get changed => _entered.join('\n\n') != _shown.join('\n\n');

  void _add() {
    _rows.add(_FilterRow());
    notifyListeners();
  }

  void _remove(_FilterRow row) {
    _rows.remove(row);
    notifyListeners();
    WidgetsBinding.instance.addPostFrameCallback((_) => row.dispose());
  }

  void _choose(_FilterRow row, BridgeFilterTest test) {
    row.test = test;
    notifyListeners();
  }

  String? get problem {
    for (final (index, row) in _rows.indexed) {
      if (row.unchanged != null) continue;
      final known = RegExp(r'^(body|headers|query)(\.|$)')
          .hasMatch(row.path.text.trim());
      final empty = row.test == BridgeFilterTest.in_ && _values(row).isEmpty;
      if (known && !empty) continue;
      return 'Filter ${index + 1} needs a path under body, headers or query'
          '${switch (row.test) {
            BridgeFilterTest.exists => '.',
            BridgeFilterTest.in_ => ', and at least one value.',
            _ => ', and a value.',
          }}';
    }
    return null;
  }

  static List<String> _values(_FilterRow row) => switch (row.test) {
    BridgeFilterTest.exists => const [],
    BridgeFilterTest.in_ => [
      for (final value in row.value.text.split(','))
        if (value.trim() case final value when value.isNotEmpty) value,
    ],
    _ => [row.value.text],
  };

  List<BridgeWebhookFilter> get filters => [
    for (final row in _rows)
      row.unchanged ??
          BridgeWebhookFilter(
            path: row.path.text.trim(),
            test: row.test,
            values: _values(row),
          ),
  ];

  @override
  void dispose() {
    for (final row in _rows) {
      row.dispose();
    }
    super.dispose();
  }
}

class WebhookFilterFields extends StatelessWidget {
  const WebhookFilterFields(this.draft, {super.key});

  final WebhookFilterDraft draft;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: draft,
    builder: (context, _) => DialogField(
      'Filters',
      notes: const [
        'Run only when every filter matches. Other requests are logged as '
            'filtered. Separate “is one of” values with commas; a value can’t '
            'contain a comma.',
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          for (final (index, row) in draft._rows.indexed) _row(index, row),
          SecondaryButton(
            label: 'Add filter',
            onPressed: draft._rows.length < _mostFilters ? draft._add : null,
            disabledReason: 'Use at most $_mostFilters filters.',
          ),
        ],
      ),
    ),
  );

  Widget _row(int index, _FilterRow row) {
    Widget entry(String name, String hint, TextEditingController text) =>
        Expanded(
          child: TextField(
            key: Key('filter-${index + 1}-$name'),
            controller: text,
            decoration: InputDecoration(isDense: true, hintText: hint),
          ),
        );
    return Row(
      key: ObjectKey(row),
      spacing: WsMetrics.space2,
      children: [
        entry('path', 'body.action', row.path),
        SettingMenu(
          title: 'Test of filter ${index + 1}',
          shown: _tests.firstWhere((test) => test.$1 == row.test).$2,
          entries: (choose) => [
            for (final (test, name) in _tests)
              MenuRow(
                label: name,
                checked: test == row.test,
                onTap: () => choose(() => draft._choose(row, test)),
              ),
          ],
        ),
        if (row.test != BridgeFilterTest.exists)
          entry(
            'value',
            row.test == BridgeFilterTest.in_ ? 'opened, reopened' : 'opened',
            row.value,
          ),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Remove filter ${index + 1}',
          onPressed: () => draft._remove(row),
        ),
      ],
    );
  }
}

class WebhookSignatureField extends StatelessWidget {
  const WebhookSignatureField(this.signature, {super.key});

  final BridgeWebhookSignature signature;

  @override
  Widget build(BuildContext context) => DialogField(
    'Signature',
    notes: [
      'Requests need an HMAC-SHA256 signature in the header '
          '${signature.header}, as ${signature.encoding}'
          '${signature.prefix.isEmpty ? '' : ' after “${signature.prefix}”'}.',
    ],
  );
}
