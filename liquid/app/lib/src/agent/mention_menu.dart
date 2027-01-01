import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/page_icon.dart';
import 'agents_section.dart';
import 'composer_trigger.dart';

bool matchesMention(String wanted, String name, [String? alias]) =>
    name.toLowerCase().contains(wanted) ||
    (alias?.toLowerCase().contains(wanted) ?? false);

Picker mentionPicker<T>(
  List<T> items,
  int chosen,
  ValueChanged<int> choose,
  ValueChanged<T> take,
  String Function(T) group, {
  TextEditingController? field,
  VoidCallback? close,
  bool loading = false,
  double? width,
}) => Picker(
  count: items.length,
  chosen: chosen,
  onChoose: choose,
  onTake: (i) => take(items[i]),
  field: field,
  onEscape: close,
  width: width,
  before: {
    for (final (i, item) in items.indexed)
      if (i == 0 || group(items[i - 1]) != group(item))
        i: MenuHeading(group(item)),
    if (loading) items.length: const MenuWidget(LoadingRow()),
  },
);

class Mentions([var String _seen = '']) extends ChangeNotifier {
  final menu = OverlayPortalController();
  var choices = const <MentionChoice>[];
  var chosen = 0;
  ComposerTrigger? trigger;
  ComposerTrigger? _dismissed;

  void ignore(String text) {
    _seen = text;
    trigger = null;
  }

  void clear(String text) {
    if (menu.isShowing) menu.hide();
    choices = const [];
    chosen = 0;
    ignore(text);
    _dismissed = null;
  }

  ComposerTrigger? follow(TextEditingValue value, {bool prose = false}) {
    final next = composerTriggerAt(value, prose: prose);
    final edited = value.text != _seen;
    _seen = value.text;
    if (sameTrigger(_dismissed, next)) return null;
    _dismissed = null;
    return trigger = edited || sameTrigger(trigger, next) ? next : null;
  }

  void show(List<MentionChoice> offered) {
    if (offered.isEmpty && choices.isEmpty) return;
    if (!listEquals(offered, choices)) chosen = 0;
    choices = offered;
    notifyListeners();
    choices.isEmpty ? menu.hide() : menu.show();
  }

  void choose(int index) {
    chosen = index;
    notifyListeners();
  }

  KeyEventResult handle(KeyEvent event, ValueChanged<MentionChoice> take) {
    if (!menu.isShowing || event is KeyUpEvent) return .ignored;
    if (event.logicalKey == .tab) {
      take(choices[chosen]);
      return .handled;
    }
    return picker(take).key(event);
  }

  Picker picker(ValueChanged<MentionChoice> take) => mentionPicker(
    choices,
    chosen,
    choose,
    take,
    MentionMenu._group,
    width: 340,
    close: () {
      _dismissed = trigger;
      trigger = null;
      show(const []);
    },
  );

  Widget anchor(
    ValueChanged<MentionChoice> take, {
    Object? within,
    required Widget child,
  }) => AnchoredMenu(
    controller: menu,
    within: within,
    height: MentionMenu.heightFor(choices),
    menu: (_) => MentionMenu(this, take),
    child: child,
  );
}

enum MentionKind(final String heading, final String sign) {
  date('Dates', '@'),
  recent('Recent Pages', '@'),
  page('Pages', '@'),
  row('Rows', '@'),
  agent('Agents', '@'),
  file('Files', '@'),
  skill('Skills', r'$'),
  builtIn('Commands', '/'),
  command('Commands', '/'),
}

typedef MentionChoice = ({
  String name,
  String? label,
  String detail,
  MentionKind kind,
  String icon,
});

String _labelOf(MentionChoice choice) => switch (choice.kind) {
  .command || .builtIn => '/${choice.name}',
  _ => choice.label ?? choice.name,
};

class const MentionMenu(
  final Mentions offers,
  final ValueChanged<MentionChoice> onChoose, {
  super.key,
}) extends StatelessWidget {
  static const _labelWidth = 220.0;

  static String _group(MentionChoice choice) => choice.kind.heading;

  static double heightFor(List<MentionChoice> choices) => Menu.heightOf([
    for (final (index, choice) in choices.indexed) ...[
      if (index == 0 || _group(choices[index - 1]) != _group(choice))
        const MenuHeading(''),
      MenuRow(label: _labelOf(choice)),
    ],
  ]);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return offers.picker(onChoose).menu((index, take) {
      final choice = offers.choices[index];
      return .custom(
        label: _labelOf(choice),
        leading: switch (choice.kind) {
          .date => Icon(
            LucideIcons.calendar,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          .page || .recent => PageIcon(choice.icon),
          .row =>
            choice.icon.isEmpty
                ? const PageIcon('')
                : Text(choice.icon, style: smallStyle(ws.textMuted)),
          .agent => AgentIcon(
            title: choice.label ?? choice.name,
            icon: choice.icon,
          ),
          .file => Icon(
            LucideIcons.file,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          .skill => Icon(
            LucideIcons.sparkles,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          .command || .builtIn => Icon(
            LucideIcons.terminal,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
        },
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: _labelWidth),
              child: OneLine(
                _labelOf(choice),
                choice.kind.sign == '@' && choice.kind != .file
                    ? null
                    : monoStyle(context),
              ),
            ),
            Expanded(
              child: Text(
                choice.detail,
                maxLines: 1,
                overflow: .ellipsis,
                textAlign: .end,
                style: smallStyle(ws.textFaint),
              ),
            ),
          ],
        ),
        onTap: take,
      );
    }, framed: true);
  }
}
