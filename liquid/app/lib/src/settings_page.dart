import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'agent/session_card_settings.dart';
import 'appearance.dart';
import 'settings/client_pages.dart';
import 'settings/host_pages.dart';
import 'settings/host_settings_pane.dart';
import 'agent/local_model_pane.dart' show localModelTexts;
import 'settings/licenses_section.dart';
import 'settings/look_rows.dart';
import 'settings/projects_pane.dart';
import 'settings/providers_pane.dart';
import 'settings/source_control_pane.dart';
import 'settings/worktrees_pane.dart';
import 'controls.dart';
import 'settings_file.dart';
import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_store.dart';
import 'settings/shortcuts_page.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'workspace/automations.dart' show DialogHeader;

enum SettingsSection(final String label) {
  general('General'),
  appearance('Appearance'),
  chat('Chat'),
  diffs('Diffs & pull requests'),
  shortcuts('Shortcuts'),
  localModel('Local model'),
  providers('Providers'),
  threads('Threads'),
  roles('Roles'),
  scheduledTasks('Scheduled tasks'),
  projects('Projects'),
  sourceControl('Source control & issues'),
  worktrees('Worktrees'),
  agentHosts('Agent hosts'),
  labs('Labs'),
  archive('Archive'),
}

const _groups = [
  (
    'Preferences',
    [
      SettingsSection.general,
      SettingsSection.appearance,
      SettingsSection.chat,
      SettingsSection.diffs,
      SettingsSection.shortcuts,
      SettingsSection.localModel,
    ],
  ),
  (
    'Agents',
    [
      SettingsSection.providers,
      SettingsSection.threads,
      SettingsSection.roles,
      SettingsSection.scheduledTasks,
    ],
  ),
  (
    'Code',
    [
      SettingsSection.projects,
      SettingsSection.sourceControl,
      SettingsSection.worktrees,
    ],
  ),
  ('Connections', [SettingsSection.agentHosts]),
  ('More', [SettingsSection.labs, SettingsSection.archive]),
];

const _settingTexts = {
  SettingsSection.general: [...notificationsTexts, licensesText],
  SettingsSection.appearance: [
    ...lookTexts,
    SettingText(timeFormatTitle, timeFormatNote),
    SettingText(usageConsumedTitle, usageConsumedNote),
  ],
  SettingsSection.localModel: localModelTexts,
  SettingsSection.providers: providersTexts,
  SettingsSection.threads: threadsTexts,
  SettingsSection.sourceControl: sourceControlTexts,
  SettingsSection.chat: chatTexts,
  SettingsSection.diffs: diffsTexts,
  SettingsSection.worktrees: worktreesTexts,
  SettingsSection.projects: projectsTexts,
  SettingsSection.labs: labsTexts,
};

class const SettingsPage({
  super.key,
  required final ShortcutController shortcuts,
  required final SettingsSection section,
  required final ValueChanged<SettingsSection> onSection,
  required final VoidCallback onClose,
  required final ValueListenable<SaveFailure?> saveFailure,
  required final VoidCallback onDismissSaveFailure,
  final AppearanceController? appearance,
  final SessionCardSettingsController? cardSettings,
  final Widget? general,
  final Widget? providers,
  final Widget? threads,
  final Widget? chat,
  final Widget? diffs,
  final Widget? sourceControl,
  final Widget? worktrees,
  final Widget? projects,
  final Widget? agentHosts,
  final Widget? labs,
  final Widget? archive,
  final Widget? roles,
  final Widget? scheduledTasks,
  final Widget? localModel,
}) extends StatefulWidget {
  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState() extends State<SettingsPage> {
  final _focus = FocusNode(debugLabel: 'settings');
  final _search = TextEditingController();
  String _query = '';
  SettingText? _searched;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focus.requestFocus());
  }

  @override
  void dispose() {
    _focus.dispose();
    _search.dispose();
    super.dispose();
  }

  void _escape() {
    if (widget.saveFailure.value != null) {
      widget.onDismissSaveFailure();
    } else {
      widget.onClose();
    }
  }

  Widget? _page(SettingsSection section) => switch (section) {
    .general => widget.general,
    .appearance => switch (widget.appearance) {
      final appearance? => AppearancePane(
        appearance: appearance,
        cardSettings: widget.cardSettings,
        lookRows: (look, onChanged) =>
            LookRows(look: look, onChanged: onChanged),
      ),
      null => null,
    },
    .shortcuts => ShortcutsPane(shortcuts: widget.shortcuts),
    .localModel => widget.localModel,
    .providers => widget.providers,
    .threads => widget.threads,
    .roles => widget.roles,
    .scheduledTasks => widget.scheduledTasks,
    .chat => widget.chat,
    .diffs => widget.diffs,
    .sourceControl => widget.sourceControl,
    .worktrees => widget.worktrees,
    .projects => widget.projects,
    .agentHosts => widget.agentHosts,
    .labs => widget.labs,
    .archive => widget.archive,
  };

  List<(String, SettingsSection, SettingText?)> _found() => [
    for (final section in SettingsSection.values)
      if (_page(section) != null) ...[
        if (section.label.toLowerCase().contains(_query))
          (section.label, section, null),
        for (final text in _settingTexts[section] ?? const <SettingText>[])
          if (text.title.toLowerCase().contains(_query) ||
              text.description.toLowerCase().contains(_query))
            (text.title, section, text),
      ],
  ];

  void _open(SettingsSection section, [SettingText? setting]) {
    _search.clear();
    setState(() {
      _query = '';
      _searched = setting;
    });
    widget.onSection(section);
  }

  Widget _navItem(SettingsSection section) {
    final ws = context.ws;
    return Semantics(
      selected: widget.section == section,
      child: Shortcuts(
        shortcuts: activateKeys,
        child: InkWell(
          key: Key('settings ${section.name}'),
          onTap: () => _open(section),
          borderRadius: .circular(WsMetrics.radius),
          child: Ink(
            height: WsMetrics.rowNav,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            decoration: BoxDecoration(
              color: widget.section == section ? ws.selected : null,
              borderRadius: .circular(WsMetrics.radius),
            ),
            child: Align(
              alignment: .centerLeft,
              child: Text(
                section.label,
                style: const TextStyle(fontWeight: WsMetrics.fwMedium),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _groupList() => Column(
    crossAxisAlignment: .stretch,
    children: [
      for (final (index, (heading, sections)) in _groups.indexed)
        if (sections.any((section) => _page(section) != null)) ...[
          Padding(
            padding: .only(
              top: index == 0 ? 0 : WsMetrics.space4,
              bottom: WsMetrics.space2,
            ),
            child: Text(
              heading,
              style: TextStyle(
                color: context.ws.textFaint,
                fontSize: WsMetrics.fsSmall,
              ),
            ),
          ),
          for (final section in sections)
            if (_page(section) != null) _navItem(section),
        ],
    ],
  );

  Widget _results() {
    final ws = context.ws;
    final found = _found();
    if (found.isEmpty) {
      return Text(
        'No results',
        style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        for (final (title, section, setting) in found)
          InkWell(
            onTap: () => _open(section, setting),
            child: Padding(
              padding: const .symmetric(vertical: WsMetrics.space2),
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(title),
                  if (title != section.label)
                    Text(
                      section.label,
                      style: TextStyle(
                        color: ws.textFaint,
                        fontSize: WsMetrics.fsSmall,
                      ),
                    ),
                ],
              ),
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return CallbackShortcuts(
      bindings: {escapeKey: _escape},
      child: Focus(
        focusNode: _focus,
        child: Row(
          crossAxisAlignment: .stretch,
          children: [
            Container(
              key: const Key('settings-nav'),
              width: 200,
              padding: const .all(WsMetrics.space4),
              decoration: BoxDecoration(
                color: ws.subtle,
                border: Border(right: BorderSide(color: ws.border)),
              ),
              child: Material(
                type: .transparency,
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    TextField(
                      key: const Key('settings-search'),
                      controller: _search,
                      decoration: const InputDecoration(
                        hintText: 'Search settings',
                        isDense: true,
                      ),
                      onChanged: (text) =>
                          setState(() => _query = text.trim().toLowerCase()),
                    ),
                    const SizedBox(height: WsMetrics.space3),
                    Expanded(
                      child: SingleChildScrollView(
                        child: _query.isEmpty ? _groupList() : _results(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  ValueListenableBuilder(
                    valueListenable: widget.saveFailure,
                    builder: (context, failure, _) => failure == null
                        ? const SizedBox.shrink()
                        : _SaveNotice(
                            text: failure.text,
                            onDismiss: widget.onDismissSaveFailure,
                          ),
                  ),
                  Expanded(
                    child: SettingsFocus(
                      setting: _searched,
                      child:
                          _page(widget.section) ??
                          ShortcutsPane(shortcuts: widget.shortcuts),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const SettingsDialog({
  super.key,
  required final VoidCallback onClose,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: onClose,
            child: ColoredBox(color: Colors.black.withValues(alpha: 0.18)),
          ),
        ),
        Center(
          child: FloatingPanel(
            key: const Key('settings'),
            width: 1060,
            constraints: const .tightFor(height: 640),
            child: Material(
              type: .transparency,
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  DialogHeader(
                    title: const Text('Settings'),
                    actions: const [],
                    onClose: onClose,
                  ),
                  Expanded(child: child),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class const _SaveNotice({
  required final String text,
  required final VoidCallback onDismiss,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(
      WsMetrics.space6,
      WsMetrics.space5,
      WsMetrics.space6,
      0,
    ),
    child: Row(
      children: [
        Expanded(child: WarningNotice(text, danger: true)),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Close',
          onPressed: onDismiss,
        ),
      ],
    ),
  );
}
