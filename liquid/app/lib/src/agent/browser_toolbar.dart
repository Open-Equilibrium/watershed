import 'package:flutter/material.dart';

import '../browser/browser_address.dart';
import '../browser/browser_engine.dart';
import '../choice_rows.dart';
import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_address_text.dart';
import 'browser_device_frame.dart';

const openPageFirst = 'Open a page first.';

class const _Address({
  required final TextEditingController controller,
  required final FocusNode focus,
  required final String? note,
  required final Widget field,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([controller, focus]),
    builder: (context, _) {
      final ws = context.ws;
      final text = controller.text;
      final still = !focus.hasFocus && text.isNotEmpty;
      final style = Theme.of(context).textTheme.bodyLarge!
          .copyWith(color: note == null ? ws.text : ws.textMuted);
      return Stack(
        alignment: .centerStart,
        children: [
          Opacity(
            opacity: still ? 0 : 1,
            alwaysIncludeSemantics: true,
            child: field,
          ),
          if (still)
            IgnorePointer(
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  if (note case final note?)
                    Text(note, style: smallStyle(ws.textFaint)),
                  Expanded(
                    child: ExcludeSemantics(
                      child: BrowserAddressText(text, style: style),
                    ),
                  ),
                ],
              ),
            ),
        ],
      );
    },
  );
}

Widget browserToolbar(
  BuildContext context, {
  required String prefix,
  required bool loading,
  required VoidCallback? back,
  required VoidCallback? forward,
  required VoidCallback? refresh,
  required TextEditingController address,
  required FocusNode focus,
  required void Function(Uri url, {required bool guessed}) navigate,
  required String search,
  required ValueChanged<String> onError,
  required List<MenuEntry> Function(ValueChanged<VoidCallback>) entries,
  String? locked,
  String? note,
  FocusOnKeyEventCallback? onKeyEvent,
  List<Widget> actions = const [],
  Listenable? listenable,
}) {
  final ws = context.ws;
  void submit(String text) {
    final Uri? url;
    try {
      url = browserAddressOf(text, search: search);
    } on FormatException catch (error) {
      onError(error.message);
      focus.requestFocus();
      return;
    }
    if (url == null) return;
    focus.unfocus();
    navigate(url, guessed: browserGuessedScheme(text, url));
  }

  final field = TextField(
    key: Key('$prefix address'),
    controller: address,
    focusNode: focus,
    enabled: locked == null,
    textInputAction: .go,
    onSubmitted: submit,
    decoration: const .collapsed(hintText: 'Search or enter URL'),
    style: TextStyle(color: ws.text),
  );
  return Container(
    height: browserToolbarHeight,
    padding: const .symmetric(horizontal: WsMetrics.space2),
    decoration: ruledBox(ws),
    child: Row(
      children: [
        LiquidIconButton(
          key: Key('$prefix back'),
          icon: LucideIcons.arrowLeft,
          tooltip: 'Back',
          disabledReason: locked ?? 'No earlier page in this tab.',
          onPressed: locked == null ? back : null,
        ),
        LiquidIconButton(
          key: Key('$prefix forward'),
          icon: LucideIcons.arrowRight,
          tooltip: 'Forward',
          disabledReason: locked ?? 'No later page in this tab.',
          onPressed: locked == null ? forward : null,
        ),
        LiquidIconButton(
          key: Key('$prefix refresh'),
          icon: LucideIcons.refreshCw,
          spinning: loading,
          tooltip: loading ? 'Stop' : 'Refresh',
          disabledReason: locked ?? openPageFirst,
          onPressed: locked == null ? refresh : null,
        ),
        Expanded(
          child: _Address(
            controller: address,
            focus: focus,
            note: note,
            field: onKeyEvent == null
                ? field
                : Focus(onKeyEvent: onKeyEvent, child: field),
          ),
        ),
        ...actions,
        MenuButton<VoidCallback>(
          key: Key('$prefix menu'),
          tooltip: 'More',
          semanticsLabel: 'Preview menu',
          icon: LucideIcons.ellipsisVertical,
          end: true,
          width: 220,
          listenable: listenable,
          onSelected: (run) => run(),
          entries: entries,
        ),
      ],
    ),
  );
}

List<MenuEntry> browserDisplayMenu(
  ValueChanged<VoidCallback> choose, {
  required bool showDevice,
  required VoidCallback toggleDevice,
  required BrowserAppearance appearance,
  required ValueChanged<BrowserAppearance> onAppearance,
  required Widget zoom,
  String? profile,
  ({String host, VoidCallback run})? askAgain,
  required VoidCallback clearCookies,
  required VoidCallback clearCache,
  bool enabled = true,
}) => [
  MenuRow(
    label: showDevice ? 'Hide device toolbar' : 'Show device toolbar',
    disabledReason: enabled ? null : openPageFirst,
    onTap: enabled ? () => choose(toggleDevice) : null,
  ),
  MenuRow.submenu(
    label: 'Appearance',
    disabledReason: enabled ? null : openPageFirst,
    submenu: choiceRows(
      [for (final choice in BrowserAppearance.values) (choice, choice.label)],
      appearance,
      (choice) => choose(() => onAppearance(choice)),
    ),
  ),
  const MenuDivider(),
  MenuWidget(zoom),
  const MenuDivider(),
  if (profile != null) MenuHeading('Profile: $profile'),
  if (askAgain case (:final host, :final run))
    MenuRow(label: 'Ask again for $host', onTap: () => choose(run)),
  MenuRow(label: 'Clear cookies', onTap: () => choose(clearCookies)),
  MenuRow(label: 'Clear cache', onTap: () => choose(clearCache)),
];
