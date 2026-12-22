import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../agent/key_pastes.dart';

BridgeHostSettings applyHostSettingsPatch(
  BridgeHostSettings settings,
  BridgeHostSettingsPatch patch,
) => BridgeHostSettings(
  settleOnMerge: patch.settleOnMerge ?? settings.settleOnMerge,
  settleAfterDays: patch.settleAfterOff
      ? null
      : patch.settleAfterDays ?? settings.settleAfterDays,
  keepPullRequests: patch.keepPullRequests ?? settings.keepPullRequests,
  startFromRemote: patch.startFromRemote ?? settings.startFromRemote,
  writingMode: patch.writingMode ?? settings.writingMode,
  customInstructions: patch.customInstructions ?? settings.customInstructions,
  followTemplates: patch.followTemplates ?? settings.followTemplates,
  snoozePresets: patch.snoozePresets ?? settings.snoozePresets,
  autoResumeLimitedThreads:
      patch.autoResumeLimitedThreads ?? settings.autoResumeLimitedThreads,
  snoozeLimitedThreads:
      patch.snoozeLimitedThreads ?? settings.snoozeLimitedThreads,
  addProjectBaseDirectory:
      patch.addProjectBaseDirectory ?? settings.addProjectBaseDirectory,
  ghqCloneLayout: patch.ghqCloneLayout ?? settings.ghqCloneLayout,
  threadTitleInstructions:
      patch.threadTitleInstructions ?? settings.threadTitleInstructions,
  worktreesDirectory: patch.worktreesDirectory ?? settings.worktreesDirectory,
  worktreeSubmodules: patch.worktreeSubmodules ?? settings.worktreeSubmodules,
  branchNamingMode: patch.branchNamingMode ?? settings.branchNamingMode,
  branchNamePrefix: patch.branchNamePrefix ?? settings.branchNamePrefix,
  branchNameInstructions:
      patch.branchNameInstructions ?? settings.branchNameInstructions,
  worktreeKeepWhen: patch.worktreeKeepWhen ?? settings.worktreeKeepWhen,
  worktreeAfter: patch.worktreeAfter ?? settings.worktreeAfter,
  worktreeSettledAfter:
      patch.worktreeSettledAfter ?? settings.worktreeSettledAfter,
  worktreeOnDelete: patch.worktreeOnDelete ?? settings.worktreeOnDelete,
  worktreeOnMerge: patch.worktreeOnMerge ?? settings.worktreeOnMerge,
  worktreeUnchanged: patch.worktreeUnchanged ?? settings.worktreeUnchanged,
  worktreePolicyOverrides: settings.worktreePolicyOverrides,
  workflows: patch.workflows ?? settings.workflows,
  autoUpdateProviders:
      patch.autoUpdateProviders ?? settings.autoUpdateProviders,
  mergeMethod: patch.mergeMethod ?? settings.mergeMethod,
  removeAgentCredits: patch.removeAgentCredits ?? settings.removeAgentCredits,
  gitFetchSeconds: patch.gitFetchSeconds ?? settings.gitFetchSeconds,
  continueAfterRestarts:
      patch.continueAfterRestarts ?? settings.continueAfterRestarts,
  keepAwake: patch.keepAwake ?? settings.keepAwake,
  suggestPrompts: patch.suggestPrompts ?? settings.suggestPrompts,
);

class LiveHost extends InheritedWidget {
  const LiveHost({super.key, required this.find, required super.child});

  final HostBackend Function() find;

  @override
  bool updateShouldNotify(LiveHost oldWidget) => false;
}

abstract class HostPane extends StatefulWidget {
  const HostPane({super.key, required this.host});

  final HostBackend host;
}

abstract class HostPaneState<W extends HostPane> extends State<W> {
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
    if (identical(oldWidget.host, widget.host)) return;
    unawaited(_saves.then((_) => read()));
  }

  Future<void> queue(Future<void> Function(HostBackend host) write) {
    final host = widget.host;
    final find = context.getInheritedWidgetOfExactType<LiveHost>()?.find;
    final save = _saves.then((_) => write(find == null ? host : find()));
    _saves = save.catchError((_) {});
    return save;
  }
}

class HostSettingsPane extends HostPane {
  const HostSettingsPane({
    super.key,
    required super.host,
    required this.title,
    required this.builder,
    this.onSaved,
  });

  final String title;
  final VoidCallback? onSaved;
  final Widget Function(
    BuildContext context,
    BridgeHostSettings settings,
    ValueChanged<BridgeHostSettingsPatch> save,
  )
  builder;

  @override
  State<HostSettingsPane> createState() => _HostSettingsPaneState();
}

abstract class SettingsState<W extends HostPane, S extends Object>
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

class _HostSettingsPaneState
    extends SettingsState<HostSettingsPane, BridgeHostSettings> {
  @override
  String get description => '${widget.title} settings';

  @override
  Future<BridgeHostSettings> load() => widget.host.hostSettings();

  void _save(BridgeHostSettingsPatch patch) => save(
    applyHostSettingsPatch(settings!, patch),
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

class SettingsPane extends StatelessWidget {
  const SettingsPane({
    super.key,
    required this.title,
    required this.children,
    this.spacing = 0,
  });

  final String title;
  final List<Widget> children;
  final double spacing;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space6,
      vertical: WsMetrics.space5,
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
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

class SettingsSectionTitle extends StatelessWidget {
  const SettingsSectionTitle(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: Text(
      title,
      style: smallStyle(context.ws.textMuted, WsMetrics.fwMedium),
    ),
  );
}

class SettingText {
  const SettingText(this.title, this.description);

  final String title;
  final String description;
}

class SettingsFocus extends InheritedWidget {
  const SettingsFocus({super.key, required this.setting, required super.child});

  final SettingText? setting;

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

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space5),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space3,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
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
                control,
              ],
            ],
          ),
          ?below,
        ],
      ),
    );
  }
}

class SettingResetIcon extends StatelessWidget {
  const SettingResetIcon({
    super.key,
    required this.label,
    required this.onPressed,
  });

  final String label;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: LucideIcons.undo2,
    tooltip: label,
    onPressed: onPressed,
  );
}

SettingRow switchSetting(
  SettingText text, {
  Key? key,
  required bool value,
  required ValueChanged<bool>? onChanged,
  bool? defaultValue,
  String? resetLabel,
}) => SettingRow.text(
  text,
  control: SettingSwitch(
    key: key,
    value: value,
    resetLabel: resetLabel,
    resetTo: value == defaultValue ? null : defaultValue,
    onChanged: onChanged,
  ),
);

SettingRow textSetting(
  SettingText text, {
  required Key fieldKey,
  required String value,
  required String hint,
  required String resetLabel,
  required ValueChanged<String> onCommit,
  String defaultValue = '',
  bool multiline = false,
}) {
  final reset = value == defaultValue
      ? null
      : SettingResetIcon(
          label: resetLabel,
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
  if (multiline) return SettingRow.text(text, control: reset, below: field);
  return SettingRow.text(
    text,
    control: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        SizedBox(width: 240, child: field),
        ?reset,
      ],
    ),
  );
}

class CommitTextField extends StatefulWidget {
  const CommitTextField({
    super.key,
    required this.value,
    required this.onCommit,
    this.hint,
    this.validate,
    this.minLines,
    this.maxLines = 1,
    this.dense = true,
    this.keepsEntry = false,
  });

  final String value;
  final ValueChanged<String> onCommit;
  final String? hint;

  final String? Function(String text)? validate;
  final int? minLines;
  final int maxLines;
  final bool dense;
  final bool keepsEntry;

  @override
  State<CommitTextField> createState() => _CommitTextFieldState();
}

class _CommitTextFieldState extends State<CommitTextField> {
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
    crossAxisAlignment: CrossAxisAlignment.end,
    children: [
      WithoutKeys(
        builder: (keys) => TextField(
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
      ),
      if (_problem case final problem?)
        Text(problem, style: smallStyle(context.ws.danger)),
    ],
  );
}

class AdvancedFold extends StatelessWidget {
  const AdvancedFold({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final focus = SettingsFocus.of(context);
    return Theme(
      data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
      child: ExpansionTile(
        initiallyExpanded:
            focus != null &&
            children.any((child) => child is SettingRow && child.text == focus),
        title: Text('Advanced', style: TextStyle(color: ws.textMuted)),
        iconColor: ws.textMuted,
        collapsedIconColor: ws.textMuted,
        shape: const Border(),
        collapsedShape: const Border(),
        tilePadding: EdgeInsets.zero,
        childrenPadding: EdgeInsets.zero,
        children: children,
      ),
    );
  }
}

class SettingSwitch extends StatelessWidget {
  const SettingSwitch({
    super.key,
    required this.value,
    required this.onChanged,
    this.resetLabel,
    this.resetTo,
  });

  final bool value;
  final ValueChanged<bool>? onChanged;
  final String? resetLabel;
  final bool? resetTo;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      if (resetLabel != null && resetTo != null && onChanged != null) ...[
        SettingResetIcon(
          label: resetLabel!,
          onPressed: () => onChanged!(resetTo!),
        ),
        const SizedBox(width: WsMetrics.space2),
      ],
      Switch(
        value: value,
        onChanged: onChanged,
        activeTrackColor: context.ws.accent,
      ),
    ],
  );
}
