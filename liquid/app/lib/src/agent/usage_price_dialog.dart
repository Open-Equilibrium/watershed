import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../rust/api/usage.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'usage_data.dart';
import 'usage_prices.dart';

Future<bool> showUsagePrices(
  BuildContext context, {
  required UsageData data,
  required Set<String?>? selected,
  required int days,
  String? model,
}) async {
  var saved = false;
  await showOwnedDialog<void>(
    context: context,
    builder: (context) => _PriceDialog(
      data: data,
      selected: selected,
      days: days,
      model: model,
      onSaved: () => saved = true,
    ),
  );
  return saved;
}

typedef _Destination = ({String? host, String label});

class _PriceDialog extends StatefulWidget {
  const _PriceDialog({
    required this.data,
    required this.selected,
    required this.days,
    required this.model,
    required this.onSaved,
  });

  final UsageData data;
  final Set<String?>? selected;
  final int days;
  final String? model;
  final VoidCallback onSaved;

  @override
  State<_PriceDialog> createState() => _PriceDialogState();
}

class _PriceDialogState extends State<_PriceDialog> {
  final _loaded = <String?, BridgeUsagePrices>{};
  final _environments = <String?, String?>{};
  var _loading = true;
  late Set<String?>? _selected = widget.selected;
  var _drafts = <PriceDraft>[];
  var _added = 0;
  var _saving = false;
  List<_Destination>? _destinations;
  final _results = <String?, String?>{};

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    await Future.wait([for (final host in widget.data.hosts) _read(host)]);
    if (!mounted) return;
    setState(() {
      _loading = false;
      final model = widget.model;
      if (model != null && !_customModels(_targets).contains(model)) {
        _drafts = [
          PriceDraft(id: 'new:${_added++}', model: model, isNew: true),
        ];
      }
    });
  }

  HostBackend? _host(String? address) =>
      widget.data.state.hostOf(address, _environments[address]);

  Future<void> _read(String? address) async {
    final host = _host(address);
    if (host == null) return;
    _environments[address] ??= widget.data.state.environmentOf(address);
    try {
      _loaded[address] = await host.usagePrices();
    } on Object {
      _loaded.remove(address);
    }
  }

  PriceTarget _target(String? host) {
    final loaded = _loaded[host];
    final offline = _host(host) == null;
    return PriceTarget(
      host: host,
      label: widget.data.label(host),
      prices: offline || loaded == null
          ? null
          : {for (final price in loaded.models) price.model: price},
      aliases: offline || loaded == null
          ? null
          : {for (final alias in loaded.aliases) alias.model: alias.countedAs},
      unavailable: offline
          ? 'Offline'
          : loaded == null
          ? (_loading ? 'Loading…' : 'Prices not loaded')
          : null,
    );
  }

  List<PriceTarget> get _targets => [
    for (final host in widget.data.hosts)
      if (_selected?.contains(host) ?? true) _target(host),
  ];

  List<String> _customModels(List<PriceTarget> targets) => {
    for (final target in targets) ...[
      ...?target.prices?.keys,
      ...?target.aliases?.keys,
    ],
  }.toList()..sort();

  List<String> _knownModels(List<PriceTarget> targets) => {
    ..._customModels(targets),
    for (final target in targets)
      for (final bucket
          in widget.data.summary(target.host, widget.days)?.buckets ??
              const <BridgeUsageBucket>[])
        bucket.model,
  }.toList()..sort();

  List<PriceDraft> get _staged => [
    for (final draft in _drafts)
      if (!draft.empty) draft,
  ];

  List<_Destination> get _failed => [
    for (final destination in _destinations ?? const <_Destination>[])
      if (_results[destination.host] != null) destination,
  ];

  void _put(PriceDraft draft) => setState(() {
    final at = _drafts.indexWhere((entry) => entry.id == draft.id);
    if (draft.untouched) {
      if (at >= 0) _drafts.removeAt(at);
    } else if (at >= 0) {
      _drafts[at] = draft;
    } else {
      _drafts.add(draft);
    }
    _forget();
  });

  void _forget() {
    _destinations = null;
    _results.clear();
  }

  void _discard() => setState(() {
    _drafts = [];
    _forget();
  });

  void _add() =>
      _put(PriceDraft(id: 'new:${_added++}', model: '', isNew: true));

  void _remove(PriceDraft row) {
    if (row.isNew) {
      setState(() {
        _drafts.removeWhere((entry) => entry.id == row.id);
        _forget();
      });
    } else {
      _put(row.copy(removed: !row.removed));
    }
  }

  void _select(Set<String?>? hosts) => setState(() {
    _selected = hosts;
    final custom = _customModels(_targets);
    _drafts = [
      for (final draft in _drafts)
        if (!draft.modelOnly || !custom.contains(draft.model.trim())) draft,
    ];
    _forget();
  });

  void _editCell(
    List<PriceTarget> targets,
    PriceDraft row,
    PriceField field,
    String value,
  ) {
    final cell = priceCell(targets, row.model, field);
    final values = {...row.values, field: value};
    if (!row.isNew &&
        cell.placeholder != 'Mixed' &&
        cell.placeholder != 'Unavailable' &&
        value == cell.value) {
      values.remove(field);
    }
    _put(row.copy(values: values));
  }

  void _editAlias(List<PriceTarget> targets, PriceDraft row, String value) {
    final cell = aliasCell(targets, row.model);
    final restored =
        !row.isNew &&
        cell.placeholder != 'Mixed' &&
        cell.placeholder != 'Unavailable' &&
        value == cell.value;
    _put(
      restored
          ? row.copy(
              alias: () => null,
              values: value.isEmpty ? row.values : const {},
            )
          : row.copy(alias: () => value),
    );
  }

  Future<void> _save(List<PriceTarget> selected) async {
    if (_saving) return;
    final retry = _failed;
    final destinations = retry.isNotEmpty
        ? retry
        : [
            for (final target in selected)
              (host: target.host, label: target.label),
          ];
    final drafts = _staged;
    if (destinations.isEmpty || drafts.isEmpty) return;
    setState(() {
      _saving = true;
      _destinations = retry.isNotEmpty ? _destinations : destinations;
      for (final destination in destinations) {
        _results.remove(destination.host);
      }
    });
    await Future.wait([
      for (final destination in destinations) _write(destination.host, drafts),
    ]);
    if (!mounted) return;
    setState(() {
      _saving = false;
      if (_failed.isEmpty) _drafts = [];
    });
  }

  Future<void> _write(String? address, List<PriceDraft> drafts) async {
    final target = _target(address);
    final plan = priceChanges(target, drafts);
    final host = _host(address);
    var problem = target.unavailable ?? plan.errors.values.firstOrNull;
    if (problem == null && !changesNothing(plan.changes)) {
      try {
        await host!.setUsagePrices(plan.changes);
        widget.onSaved();
        await _read(address);
      } on Object catch (error) {
        problem = '$error';
      }
    }
    if (mounted) setState(() => _results[address] = problem);
  }

  Map<String, String> _errors(
    List<PriceTarget> targets,
    List<String> custom,
    Set<String> awaiting,
  ) {
    final staged = _staged;
    final errors = <String, String>{
      for (final target in targets)
        if (target.unavailable == null) ...priceChanges(target, staged).errors,
    };
    for (final draft in staged) {
      if (!draft.isNew) continue;
      final model = draft.model.trim();
      if (model.isEmpty) {
        errors[draft.id] = 'Enter a model ID.';
      } else if (_destinations == null &&
          (custom.contains(model) ||
              _drafts.any(
                (other) => other.id != draft.id && other.model.trim() == model,
              ))) {
        errors[draft.id] =
            'This model already has a row. Edit its prices there.';
      } else if (draft.modelOnly) {
        awaiting.add(draft.id);
      }
    }
    return errors;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final targets = _targets;
    final custom = _customModels(targets);
    final failed = _failed;
    final awaiting = <String>{};
    final errors = _errors(targets, custom, awaiting);
    final staged = _staged;
    final changed = staged.isNotEmpty;
    final locked = _saving || failed.isNotEmpty;
    final destination = targets.length == 1
        ? targets.single.label
        : '${targets.length} agent hosts';
    final canSave =
        !_saving &&
        (changed || failed.isNotEmpty) &&
        (failed.isNotEmpty || (errors.isEmpty && targets.isNotEmpty));
    return CallbackShortcuts(
      bindings: {
        const Keys(LogicalKeyboardKey.escape).activator: () {
          if (!_saving) Navigator.of(context).pop();
        },
      },
      child: PopScope(
        canPop: !_saving,
        child: Focus(
          autofocus: true,
          child: Dialog(
            backgroundColor: Colors.transparent,
            elevation: 0,
            child: FloatingPanel(
              constraints: const BoxConstraints(maxWidth: 896),
              padding: const EdgeInsets.all(WsMetrics.space5),
              child: Material(
                type: MaterialType.transparency,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: WsMetrics.space3,
                  children: [
                    Text(
                      'Custom model prices',
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    Text(
                      'Prices and mappings apply to all past and future usage '
                      'on the agent hosts you select.',
                      style: muted,
                    ),
                    Row(
                      spacing: WsMetrics.space2,
                      children: [
                        Text('Apply to', style: muted),
                        Flexible(
                          child: _applyTo(
                            destination,
                            enabled:
                                !_saving &&
                                !staged.any((draft) => !draft.modelOnly),
                          ),
                        ),
                        const Spacer(),
                        Text('USD / million tokens', style: muted),
                      ],
                    ),
                    Flexible(
                      child: SingleChildScrollView(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          spacing: WsMetrics.space3,
                          children: [
                            if (targets.isEmpty)
                              Text(
                                widget.data.hosts.isEmpty
                                    ? 'Connect an agent host to set model '
                                          'prices.'
                                    : 'Select an agent host to see and change '
                                          'its model prices.',
                                style: muted,
                              )
                            else ...[
                              _table(targets, custom, errors, awaiting, locked),
                              Text(
                                'Blank cache rates use the input price. Enter '
                                '0 for free tokens. A mapped model’s usage '
                                'counts as the model it maps to.'
                                '${targets.length > 1 ? ' Mixed cells keep each agent host’s rate until you edit them.' : ''}',
                                style: muted,
                              ),
                            ],
                            if (_destinations case final destinations?)
                              for (final entry in destinations)
                                _status(context, entry),
                          ],
                        ),
                      ),
                    ),
                    Row(
                      spacing: WsMetrics.space2,
                      children: [
                        Expanded(
                          child: Text(
                            changed ? 'Changes apply to $destination' : '',
                            style: muted,
                          ),
                        ),
                        SecondaryButton(
                          focusable: true,
                          label: 'Close',
                          onPressed: _saving
                              ? null
                              : () => Navigator.of(context).pop(),
                          disabledReason: _saving ? 'Saving…' : null,
                        ),
                        if (changed)
                          SecondaryButton(
                            focusable: true,
                            label: failed.isNotEmpty
                                ? 'Discard pending changes'
                                : 'Discard changes',
                            onPressed: _saving ? null : _discard,
                            disabledReason: _saving ? 'Saving…' : null,
                          ),
                        PrimaryButton(
                          focusable: true,
                          label: _saving
                              ? 'Saving…'
                              : failed.isNotEmpty
                              ? 'Retry failed saves'
                              : 'Save changes',
                          onPressed: canSave
                              ? () => unawaited(_save(targets))
                              : null,
                          disabledReason: canSave
                              ? null
                              : _saving
                              ? 'Saving…'
                              : errors.isNotEmpty
                              ? 'Fix the rows marked above first'
                              : 'There is nothing to save',
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _applyTo(String destination, {required bool enabled}) =>
      MenuButton<void>(
        width: 280,
        enabled: enabled,
        trigger: (open) => Opacity(
          opacity: open == null ? 0.45 : 1,
          child: GhostButton(
            focusable: true,
            label: _selected == null ? 'All agent hosts' : destination,
            icon: LucideIcons.chevronDown,
            onPressed: open ?? () {},
          ),
        ),
        entries: (_) => [
          MenuRow(
            label: 'All agent hosts',
            checked: _selected == null,
            onTap: () => _select(_selected == null ? {} : null),
          ),
          const MenuDivider(),
          for (final host in widget.data.hosts)
            MenuRow(
              label: widget.data.label(host),
              detail: _target(host).unavailable,
              checked: _selected?.contains(host) ?? true,
              onTap: () {
                final next = {for (final target in _targets) target.host};
                if (!next.remove(host)) next.add(host);
                _select(next.length == widget.data.hosts.length ? null : next);
              },
            ),
        ],
      );

  Widget _status(BuildContext context, _Destination destination) {
    final ws = context.ws;
    final problem = _results[destination.host];
    final pending = !_results.containsKey(destination.host);
    return Row(
      spacing: WsMetrics.space3,
      children: [
        Expanded(
          child: Text(destination.label, style: smallStyle(ws.textMuted)),
        ),
        Flexible(
          child: Text(
            pending
                ? 'Saving…'
                : problem == null
                ? 'Saved'
                : 'Not saved · $problem',
            textAlign: TextAlign.end,
            style: smallStyle(problem == null ? ws.textMuted : ws.danger),
          ),
        ),
      ],
    );
  }

  Widget _table(
    List<PriceTarget> targets,
    List<String> custom,
    Map<String, String> errors,
    Set<String> awaiting,
    bool locked,
  ) {
    final ws = context.ws;
    final added = {
      for (final draft in _drafts)
        if (draft.isNew) draft.model.trim(),
    };
    final rows = [
      for (final model in custom)
        if (_destinations == null || !added.contains(model))
          _drafts.where((draft) => draft.id == 'model:$model').firstOrNull ??
              PriceDraft(id: 'model:$model', model: model, isNew: false),
      for (final draft in _drafts)
        if (draft.isNew) draft,
    ];
    final known = _knownModels(targets);
    final unmapped = [
      for (final model in known)
        if (targets.every(
          (target) => !(target.aliases?.containsKey(model) ?? false),
        ))
          model,
    ];
    final header = smallStyle(ws.textFaint);
    return LayoutBuilder(
      builder: (context, constraints) => SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: SizedBox(
          width: math.max(720, constraints.maxWidth),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Container(
                decoration: ruledBox(ws),
                child: _PriceRow(
                  model: Text('Model ID', style: header),
                  alias: Text('Map to', style: header),
                  rates: [
                    for (final field in PriceField.values)
                      Text(field.label, style: header),
                  ],
                  action: LiquidIconButton(
                    icon: LucideIcons.plus,
                    tooltip: 'Add model price',
                    onPressed: locked ? null : _add,
                    disabledReason: locked ? 'Saving first' : null,
                  ),
                ),
              ),
              if (rows.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space4),
                  child: Text(
                    targets.any((target) => target.prices == null)
                        ? 'Some agent host prices are unavailable.'
                        : 'No custom prices or mappings. Add a row to set one.',
                    textAlign: TextAlign.center,
                    style: smallStyle(ws.textMuted),
                  ),
                ),
              for (final row in rows)
                _row(
                  targets,
                  row,
                  suggestions: custom,
                  known: known,
                  unmapped: unmapped,
                  error: awaiting.contains(row.id) ? null : errors[row.id],
                  locked: locked,
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _row(
    List<PriceTarget> targets,
    PriceDraft row, {
    required List<String> suggestions,
    required List<String> known,
    required List<String> unmapped,
    required String? error,
    required bool locked,
  }) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final cell = aliasCell(targets, row.model);
    final alias = (row.alias ?? cell.value).trim();
    final named = row.model.isEmpty ? 'new model' : row.model;
    return Container(
      key: ValueKey(row.id),
      decoration: ruledBox(ws),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PriceRow(
            model: row.isNew
                ? _Cell(
                    label: 'New model ID',
                    value: row.model,
                    hint: 'Model ID',
                    enabled: !locked,
                    autofocus: row.model.isEmpty,
                    choices: [
                      for (final model in known)
                        if (!suggestions.contains(model)) model,
                    ],
                    onChanged: (value) => _put(row.copy(model: value)),
                  )
                : Text(
                    row.model,
                    style: TextStyle(
                      color: row.removed ? ws.textMuted : ws.text,
                      decoration: row.removed
                          ? TextDecoration.lineThrough
                          : null,
                    ),
                  ),
            alias: row.removed
                ? null
                : _Cell(
                    label: 'Map $named to model',
                    value: row.alias ?? cell.value,
                    hint: row.isNew ? 'Optional' : cell.placeholder,
                    enabled: !locked,
                    choices: unmapped,
                    onChanged: (value) => _editAlias(targets, row, value),
                  ),
            rates: row.removed || alias.isNotEmpty
                ? null
                : [
                    for (final field in PriceField.values)
                      _rate(targets, row, field, named, locked),
                  ],
            instead: row.removed
                ? Text('Automatic pricing after saving', style: muted)
                : alias.isNotEmpty
                ? Text('Counted as $alias', style: muted)
                : null,
            action: LiquidIconButton(
              icon: row.isNew ? LucideIcons.x : LucideIcons.rotateCcw,
              tooltip: row.removed
                  ? 'Undo reset'
                  : row.isNew
                  ? 'Remove row'
                  : 'Reset to automatic',
              semanticsLabel: row.removed
                  ? 'Undo reset for ${row.model}'
                  : row.isNew
                  ? 'Remove new model'
                  : 'Reset price for ${row.model} to automatic',
              onPressed: locked ? null : () => _remove(row),
              disabledReason: locked ? 'Saving first' : null,
            ),
          ),
          if (error != null)
            Padding(
              padding: const EdgeInsets.only(bottom: WsMetrics.space1),
              child: Text(error, style: smallStyle(ws.danger)),
            ),
        ],
      ),
    );
  }

  Widget _rate(
    List<PriceTarget> targets,
    PriceDraft row,
    PriceField field,
    String named,
    bool locked,
  ) {
    final cell = priceCell(targets, row.model, field);
    return _Cell(
      label: '${field.label} price for $named',
      value: row.values[field] ?? (row.isNew ? '' : cell.value),
      hint: row.isNew
          ? (field.optional ? 'Input rate' : '0.00')
          : cell.placeholder,
      enabled: !locked,
      numeric: true,
      onChanged: (value) => _editCell(targets, row, field, value),
    );
  }
}

class _PriceRow extends StatelessWidget {
  const _PriceRow({
    required this.model,
    required this.alias,
    required this.rates,
    required this.action,
    this.instead,
  });

  final Widget model;
  final Widget? alias;
  final List<Widget>? rates;
  final Widget? instead;
  final Widget action;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
    child: Row(
      spacing: WsMetrics.space2,
      children: [
        Expanded(flex: 22, child: model),
        if (alias case final alias?) Expanded(flex: 18, child: alias),
        if (rates case final rates?)
          for (final rate in rates) Expanded(flex: 15, child: rate)
        else
          Expanded(
            flex: alias == null ? 78 : 60,
            child: instead ?? const SizedBox.shrink(),
          ),
        SizedBox(width: WsMetrics.sizeButton, child: action),
      ],
    ),
  );
}

class _Cell extends StatefulWidget {
  const _Cell({
    required this.label,
    required this.value,
    required this.hint,
    required this.enabled,
    required this.onChanged,
    this.choices = const [],
    this.numeric = false,
    this.autofocus = false,
  });

  final String label;
  final String value;
  final String hint;
  final bool enabled;
  final bool numeric;
  final bool autofocus;
  final List<String> choices;
  final ValueChanged<String> onChanged;

  @override
  State<_Cell> createState() => _CellState();
}

class _CellState extends State<_Cell> {
  late final _text = TextEditingController(text: widget.value);

  @override
  void didUpdateWidget(_Cell old) {
    super.didUpdateWidget(old);
    if (widget.value != _text.text) _text.text = widget.value;
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: widget.label,
    child: TextField(
      key: Key(widget.label),
      controller: _text,
      enabled: widget.enabled,
      autofocus: widget.autofocus,
      autocorrect: false,
      enableSuggestions: false,
      onChanged: widget.onChanged,
      keyboardType: widget.numeric
          ? const TextInputType.numberWithOptions(decimal: true)
          : null,
      inputFormatters: [
        if (widget.numeric)
          TextInputFormatter.withFunction(
            (old, next) => isRateEdit(old.text, next.text) ? next : old,
          ),
      ],
      decoration: InputDecoration(
        isDense: true,
        hintText: widget.hint,
        suffixIcon: widget.choices.isEmpty || !widget.enabled
            ? null
            : MenuButton<String>(
                icon: LucideIcons.chevronDown,
                tooltip: 'Known models',
                width: 280,
                entries: (choose) => [
                  for (final choice in widget.choices)
                    MenuRow(label: choice, onTap: () => choose(choice)),
                ],
                onSelected: widget.onChanged,
              ),
      ),
    ),
  );
}
