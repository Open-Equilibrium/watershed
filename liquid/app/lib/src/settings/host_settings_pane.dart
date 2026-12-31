import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const LiveHost({
  super.key,
  required final HostBackend Function() find,
  required super.child,
}) extends InheritedWidget {
  @override
  bool updateShouldNotify(LiveHost oldWidget) => false;
}

abstract class const HostPane({super.key, required final HostBackend host})
    extends StatefulWidget;

abstract class HostPaneState<W extends HostPane>() extends State<W> {
  Future<void> _saves = Future.value();

  Future<void> read();

  @override
  void initState() {
    super.initState();
    unawaited(read());
  }

  @override
  void didUpdateWidget(W oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.host, widget.host)) unawaited(readAgain());
  }

  Future<void> readAgain() => _saves.then((_) => mounted ? read() : null);

  Future<void> queue(Future<void> Function(HostBackend host) write) {
    final host = widget.host;
    final find = context.getInheritedWidgetOfExactType<LiveHost>()?.find;
    final save = _saves.then((_) => write(find == null ? host : find()));
    _saves = save.catchError((_) {});
    return save;
  }
}

class const HostSettingsPane({
  super.key,
  required super.host,
  required final String title,
  required final Widget Function(
    BuildContext context,
    BridgeHostSettings settings,
    ValueChanged<BridgeHostSettingsPatch> save,
  )
  builder,
  final VoidCallback? onSaved,
}) extends HostPane {
  @override
  State<HostSettingsPane> createState() => _HostSettingsPaneState();
}

abstract class SettingsState<W extends HostPane, S extends Object>()
    extends HostPaneState<W> {
  S? settings;
  String? problem;

  String get description;
  Future<S> load();

  @override
  Future<void> read() async {
    try {
      final result = await load();
      if (!mounted) return;
      setState(() {
        if (settings == null) problem = null;
        settings = result;
      });
    } on Object catch (error) {
      if (mounted && settings == null) {
        setState(() => problem = 'Could not read the $description: $error');
      }
    }
  }

  void save(
    S next,
    Future<void> Function(HostBackend host) write, {
    VoidCallback? onSaved,
  }) {
    setState(() {
      settings = next;
      problem = null;
    });
    final pending = queue(write);
    final queued = _saves;
    unawaited(
      pending.then((_) => onSaved?.call()).catchError((Object error) {
        if (!mounted || queued != _saves) return;
        setState(() => problem = 'Could not save the $description: $error');
        unawaited(read());
      }),
    );
  }
}

class _HostSettingsPaneState()
    extends SettingsState<HostSettingsPane, BridgeHostSettings> {
  @override
  String get description => '${widget.title} settings';

  @override
  Future<BridgeHostSettings> load() => widget.host.hostSettings();

  void _save(BridgeHostSettingsPatch patch) => save(
    patchedHostSettings(settings: settings!, patch: patch),
    (host) => host.updateHostSettings(patch),
    onSaved: () => widget.onSaved?.call(),
  );

  @override
  Widget build(BuildContext context) => SettingsPane(
    title: widget.title,
    children: [
      if (settings case final current?)
        widget.builder(context, current, _save)
      else if (problem == null)
        const LoadingRow(),
      if (problem case final message?) WarningNotice(message, danger: true),
    ],
  );
}

class const SettingsPane({
  super.key,
  required final String title,
  required final List<Widget> children,
  final double spacing = 0,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const .symmetric(
      horizontal: WsMetrics.space6,
      vertical: WsMetrics.space5,
    ),
    child: Column(
      crossAxisAlignment: .start,
      spacing: spacing,
      children: [
        Text(
          title,
          style: Theme.of(context).textTheme.titleMedium
              ?.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        if (spacing == 0) const SizedBox(height: WsMetrics.space5),
        ...children,
      ],
    ),
  );
}

class const SettingText(final String title, final String _description) {
  String get description => shownKeys(_description);
  String get resetLabel => 'Reset ${title.toLowerCase()} to default';
}

class const SettingsFocus({
  super.key,
  required final SettingText? setting,
  required super.child,
}) extends InheritedWidget {
  static SettingText? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<SettingsFocus>()?.setting;

  @override
  bool updateShouldNotify(SettingsFocus old) => setting != old.setting;
}

class SettingRow extends StatelessWidget {
  const SettingRow({
    super.key,
    required this.title,
    required this.description,
    this.control,
    this.below,
    this.reset,
  }) : text = null;

  SettingRow.text(
    SettingText text, {
    super.key,
    this.control,
    this.below,
    this.reset,
  }) : text = text,
       title = text.title,
       description = text.description;

  final SettingText? text;
  final String title;
  final String description;
  final Widget? control;

  final Widget? reset;

  final Widget? below;

  static Widget named(BuildContext context, Widget control, [String? name]) =>
      Semantics(
        label:
            name ?? context.findAncestorWidgetOfExactType<SettingRow>()?.title,
        child: control,
      );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const .only(bottom: WsMetrics.space5),
      child: Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          LayoutBuilder(
            builder: (context, box) => Row(
              crossAxisAlignment: .start,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(
                        title,
                        style: const TextStyle(fontWeight: WsMetrics.fwMedium),
                      ),
                      Text(description, style: compactStyle(ws.textMuted)),
                    ],
                  ),
                ),
                if (reset case final reset?) ...[
                  reset,
                  const SizedBox(width: WsMetrics.space2),
                ],
                if (control case final control?) ...[
                  const SizedBox(width: WsMetrics.space5),
                  ConstrainedBox(
                    constraints: .new(maxWidth: box.maxWidth / 2),
                    child: control,
                  ),
                ],
              ],
            ),
          ),
          ?below,
        ],
      ),
    );
  }
}

class const SettingResetIcon({
  super.key,
  required final String label,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: LucideIcons.undo2,
    tooltip: label,
    onPressed: onPressed,
  );
}

SettingRow choiceSetting<T>(
  SettingText text, {
  required T value,
  required T defaultValue,
  required List<(T, String)> options,
  required ValueChanged<T> onChanged,
  String? resetLabel,
  bool inline = false,
}) {
  final control = Segments<T>(
    dense: true,
    options: options,
    selected: value,
    onSelect: onChanged,
  );
  return .text(
    text,
    reset: value == defaultValue
        ? null
        : SettingResetIcon(
            label: resetLabel ?? text.resetLabel,
            onPressed: () => onChanged(defaultValue),
          ),
    control: inline ? control : null,
    below: inline ? null : control,
  );
}

SettingRow switchSetting(
  SettingText text, {
  Key? key,
  required bool value,
  required ValueChanged<bool>? onChanged,
  bool? defaultValue,
  String? resetLabel,
}) => .text(
  text,
  control: SettingSwitch(
    key: key,
    value: value,
    resetLabel: resetLabel ?? text.resetLabel,
    resetTo: value == defaultValue ? null : defaultValue,
    onChanged: onChanged,
  ),
);

SettingRow textSetting(
  SettingText text, {
  required Key fieldKey,
  required String value,
  required String hint,
  required ValueChanged<String> onCommit,
  String? resetLabel,
  String defaultValue = '',
  bool multiline = false,
}) {
  final reset = value == defaultValue
      ? null
      : SettingResetIcon(
          label: resetLabel ?? text.resetLabel,
          onPressed: () => onCommit(defaultValue),
        );
  final field = CommitTextField(
    key: fieldKey,
    value: value,
    hint: hint,
    minLines: multiline ? 4 : null,
    maxLines: multiline ? 4 : 1,
    onCommit: onCommit,
  );
  if (multiline) return .text(text, control: reset, below: field);
  return .text(
    text,
    control: Row(
      mainAxisSize: .min,
      children: [
        Flexible(child: SizedBox(width: 240, child: field)),
        ?reset,
      ],
    ),
  );
}

class const CommitTextField({
  super.key,
  required final String value,
  required final ValueChanged<String> onCommit,
  final String? hint,
  final String? Function(String text)? validate,
  final int? minLines,
  final int maxLines = 1,
  final bool dense = true,
  final bool keepsEntry = false,
  final String? name,
}) extends StatefulWidget {
  @override
  State<CommitTextField> createState() => _CommitTextFieldState();
}

class _CommitTextFieldState() extends State<CommitTextField> {
  late final _text = TextEditingController(text: widget.value);
  final _focus = FocusNode();
  String? _problem;

  @override
  void initState() {
    super.initState();
    _focus.addListener(_commitOnBlur);
  }

  @override
  void didUpdateWidget(CommitTextField old) {
    super.didUpdateWidget(old);
    if (!widget.keepsEntry && old.value != widget.value && !_focus.hasFocus) {
      _text.text = widget.value;
    }
  }

  @override
  void dispose() {
    _focus
      ..removeListener(_commitOnBlur)
      ..dispose();
    _text.dispose();
    super.dispose();
  }

  void _commitOnBlur() {
    if (!_focus.hasFocus) _commit();
  }

  void _commit() {
    final text = _text.text.trim();
    final problem = widget.validate?.call(text);
    setState(() => _problem = problem);
    if (problem == null && text != widget.value) widget.onCommit(text);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .end,
    children: [
      WithoutKeys(
        builder: (keys) => SettingRow.named(
          context,
          TextField(
            controller: _text,
            focusNode: _focus,
            minLines: widget.minLines,
            maxLines: widget.maxLines,
            onSubmitted: (_) => _commit(),
            decoration: InputDecoration(
              hintText: widget.hint,
              isDense: widget.dense,
            ),
            inputFormatters: [keys],
            contextMenuBuilder: keys.menu,
          ),
          widget.name,
        ),
      ),
      if (_problem case final problem?)
        Text(problem, style: smallStyle(context.ws.danger)),
    ],
  );
}

class const SettingsFold({
  super.key,
  required final String title,
  required final List<Widget> children,
  final TextStyle? titleStyle,
  final bool open = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final focus = SettingsFocus.of(context);
    return Theme(
      data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
      child: ExpansionTile(
        internalAddSemanticForOnTap: true,
        initiallyExpanded:
            open ||
            focus != null &&
                children.any(
                  (child) => child is SettingRow && child.text == focus,
                ),
        title: Text(title, style: titleStyle ?? TextStyle(color: ws.textMuted)),
        iconColor: ws.textMuted,
        collapsedIconColor: ws.textMuted,
        shape: const Border(),
        collapsedShape: const Border(),
        tilePadding: .zero,
        childrenPadding: .zero,
        children: children,
      ),
    );
  }
}

class const SettingSwitch({
  super.key,
  required final bool value,
  required final ValueChanged<bool>? onChanged,
  final String? resetLabel,
  final bool? resetTo,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: .min,
    children: [
      if (resetLabel != null && resetTo != null && onChanged != null) ...[
        SettingResetIcon(
          label: resetLabel!,
          onPressed: () => onChanged!(resetTo!),
        ),
        const SizedBox(width: WsMetrics.space2),
      ],
      SettingRow.named(
        context,
        Switch(
          value: value,
          onChanged: onChanged,
          activeTrackColor: context.ws.accent,
        ),
      ),
    ],
  );
}
