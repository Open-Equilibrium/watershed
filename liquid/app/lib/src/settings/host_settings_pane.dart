import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../held.dart';
import '../pasted_keys/key_pastes.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../owns.dart';
import '../setting_text.dart';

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

abstract class HostPaneState<W extends HostPane>()
    extends State<W>
    with Holds<W> {
  Future<void> _saves = Future.value();

  @override
  void didUpdateWidget(W oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.host, widget.host)) unawaited(readAgain());
  }

  Future<void> readAgain() => _saves.then((_) => mounted ? readHeld() : null);

  Future<void> queue(Future<void> Function(HostBackend host) write) {
    final host = widget.host;
    final find = context.getInheritedWidgetOfExactType<LiveHost>()?.find;
    final save = _saves.then((_) => write(find == null ? host : find()));
    _saves = save.catchError((_) {});
    return save;
  }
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

class const SettingRow({
  super.key,
  required final String title,
  required final String description,
  final Widget? control,
  final Widget? reset,
  final Widget? below,
}) extends StatelessWidget {
  SettingRow.text(
    SettingText text, {
    Key? key,
    Widget? control,
    Widget? reset,
    Widget? below,
  }) : this(
         key: key,
         title: text.title,
         description: text.description,
         control: control,
         reset: reset,
         below: below,
       );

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
                      if (description.isNotEmpty)
                        Text(description, style: compactStyle(ws.textMuted)),
                    ],
                  ),
                ),
                if (control != null || reset != null)
                  const SizedBox(width: WsMetrics.space5),
                ?reset,
                if (control != null && reset != null)
                  const SizedBox(width: WsMetrics.space2),
                if (control case final control?)
                  ConstrainedBox(
                    constraints: .new(maxWidth: box.maxWidth / 2),
                    child: control,
                  ),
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
  final bool number = false,
  final bool commitOnBlur = true,
  final double? width,
}) extends StatefulWidget {
  @override
  State<CommitTextField> createState() => _CommitTextFieldState();
}

class _CommitTextFieldState() extends State<CommitTextField> with Owns {
  late final _text = own(TextEditingController(text: widget.value));
  late final _focus = own(FocusNode());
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

  void _commitOnBlur() {
    if (widget.commitOnBlur && !_focus.hasFocus) _commit();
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
      SizedBox(
        width: widget.width,
        child: WithoutKeys(
          builder: (keys) => SettingRow.named(
            context,
            TextField(
              controller: _text,
              focusNode: _focus,
              keyboardType: widget.number ? .number : null,
              textAlign: widget.number ? .end : .start,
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
  final String? count,
  final List<SettingText> finds = const [],
  final bool open = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final found = SettingsFocus.of(context)?.title;
    final opens = open || finds.any((setting) => setting.title == found);
    return Theme(
      data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
      child: ExpansionTile(
        key: ValueKey(opens),
        internalAddSemanticForOnTap: true,
        initiallyExpanded: opens,
        title: Row(
          children: [
            Expanded(
              child: Text(
                title,
                style: titleStyle ?? TextStyle(color: ws.textMuted),
              ),
            ),
            if (count case final count?)
              Text(count, style: compactStyle(ws.textMuted)),
          ],
        ),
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
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SettingRow.named(
    context,
    Switch(
      value: value,
      onChanged: onChanged,
      activeTrackColor: context.ws.accent,
    ),
  );
}
