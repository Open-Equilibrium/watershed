import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// T3 Code's settings after [patch], as the host saves them: a field the patch leaves unset keeps
/// its value.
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
);

/// Builds one settings page from the T3 Code settings the host holds. Each change is shown at once
/// and saved in order; a save that fails shows a notice and reads the host's values again, unless
/// a later change has superseded it.
class HostSettingsPane extends StatefulWidget {
  const HostSettingsPane({
    super.key,
    required this.host,
    required this.title,
    required this.builder,
  });

  final HostBackend host;
  final String title;
  final Widget Function(
    BuildContext context,
    BridgeHostSettings settings,
    ValueChanged<BridgeHostSettingsPatch> save,
  )
  builder;

  @override
  State<HostSettingsPane> createState() => _HostSettingsPaneState();
}

class _HostSettingsPaneState extends State<HostSettingsPane> {
  BridgeHostSettings? _settings;
  String? _problem;
  int _generation = 0;
  Future<void> _saves = Future.value();

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final settings = await widget.host.hostSettings();
      if (mounted) setState(() => _settings = settings);
    } on Object catch (error) {
      if (mounted) {
        setState(
          () =>
              _problem = 'Could not read the ${widget.title} settings: $error',
        );
      }
    }
  }

  void _save(BridgeHostSettingsPatch patch) {
    final current = _settings;
    if (current == null) return;
    final generation = ++_generation;
    setState(() {
      _settings = applyHostSettingsPatch(current, patch);
      _problem = null;
    });
    final save = _saves.then((_) => widget.host.updateHostSettings(patch));
    _saves = save.catchError((_) {});
    unawaited(
      save.catchError((Object error) {
        if (!mounted || generation != _generation) return;
        setState(
          () =>
              _problem = 'Could not save the ${widget.title} settings: $error',
        );
        unawaited(_read());
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final settings = _settings;
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space6,
        WsMetrics.space5,
        WsMetrics.space6,
        WsMetrics.space5,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            widget.title,
            style: Theme.of(context).textTheme.titleMedium
                ?.copyWith(fontWeight: WsMetrics.fwSemibold),
          ),
          const SizedBox(height: WsMetrics.space5),
          if (settings != null)
            widget.builder(context, settings, _save)
          else if (_problem == null)
            const LoadingRow(),
          if (_problem case final problem?)
            WarningNotice(problem, danger: true),
        ],
      ),
    );
  }
}

/// The title of a group of settings on a page, in the muted style of T3 Code's section titles.
class SettingsSectionTitle extends StatelessWidget {
  const SettingsSectionTitle(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: Text(
      title,
      style: TextStyle(
        color: context.ws.textMuted,
        fontSize: WsMetrics.fsSmall,
        fontWeight: WsMetrics.fwMedium,
      ),
    ),
  );
}

/// A setting's T3 Code title and description. A row and the Settings search read the same text.
class SettingText {
  const SettingText(this.title, this.description);

  final String title;
  final String description;
}

/// The setting that [SettingsFocus] names, which the search opened; an [AdvancedFold] holding
/// it starts expanded.
class SettingsFocus extends InheritedWidget {
  const SettingsFocus({super.key, required this.setting, required super.child});

  final SettingText? setting;

  static SettingText? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<SettingsFocus>()?.setting;

  @override
  bool updateShouldNotify(SettingsFocus old) => setting != old.setting;
}

/// A setting laid out as T3 Code's settings rows are: its title and description, then its control.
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

  /// The reset button of a setting that differs from T3 Code's default, before its control.
  final Widget? reset;

  /// A control too wide for the row's right side, shown at full width under its text.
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
                    Text(
                      description,
                      style: TextStyle(
                        color: ws.textMuted,
                        fontSize: WsMetrics.fsCompact,
                      ),
                    ),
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

/// A setting's reset button, shown only while the setting differs from T3 Code's default.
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

/// A text field that saves its text when it loses focus or is submitted, as T3 Code's draft
/// inputs do. Text that [validate] refuses stays in the field with its problem shown, and saves
/// nothing.
class CommitTextField extends StatefulWidget {
  const CommitTextField({
    super.key,
    required this.value,
    required this.onCommit,
    this.hint,
    this.validate,
    this.minLines,
    this.maxLines = 1,
  });

  final String value;
  final ValueChanged<String> onCommit;
  final String? hint;

  /// The problem with [text], or null when it may be saved.
  final String? Function(String text)? validate;
  final int? minLines;
  final int maxLines;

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
    if (old.value != widget.value && !_focus.hasFocus) {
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
      TextField(
        controller: _text,
        focusNode: _focus,
        minLines: widget.minLines,
        maxLines: widget.maxLines,
        onSubmitted: (_) => _commit(),
        decoration: InputDecoration(hintText: widget.hint, isDense: true),
      ),
      if (_problem case final problem?)
        Text(
          problem,
          style: TextStyle(
            color: context.ws.danger,
            fontSize: WsMetrics.fsSmall,
          ),
        ),
    ],
  );
}

/// T3 Code's Advanced fold: collapsed until opened, with its title in muted text. It starts open
/// when the search opened a setting in it.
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

/// The on/off control of a setting: T3 Code's switch, in the accent colour. While [onReset] is set,
/// the setting differs from T3 Code's default, and its reset button comes before the switch.
class SettingSwitch extends StatelessWidget {
  const SettingSwitch({
    super.key,
    required this.value,
    required this.onChanged,
    this.resetLabel,
    this.onReset,
  });

  final bool value;
  final ValueChanged<bool>? onChanged;
  final String? resetLabel;
  final VoidCallback? onReset;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      if (resetLabel != null && onReset != null) ...[
        SettingResetIcon(label: resetLabel!, onPressed: onReset!),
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
