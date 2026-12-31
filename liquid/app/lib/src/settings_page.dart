import 'setting_text.dart';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'agent/narrow_window.dart';
import 'finishing.dart';
import 'agent/session_card_settings.dart';
import 'appearance.dart';
import 'settings/client_pages.dart';
import 'settings/host_pages.dart';
import 'settings/host_settings_pane.dart';
import 'agent/local_model_pane.dart' show localModelTexts;
import 'settings/licenses_section.dart';
import 'settings/appearance_pane.dart';
import 'settings/setting_list.dart';
import 'settings/projects_pane.dart';
import 'settings/providers_pane.dart';
import 'settings/source_control_pane.dart';
import 'settings/worktrees_pane.dart';
import 'controls.dart';
import 'settings_file.dart';
import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_store.dart';
import 'settings/shortcuts_page.dart';
import 'search_menu.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'workspace/automations.dart' show DialogHeader;
import 'editing/spell_checker.dart';
import 'settings/spelling_settings.dart';
import 'workspace/workspace_general.dart' show workspaceTexts;
import 'owns.dart';

enum SettingsSection(final String label, final String group) {
  general('General', 'Preferences'),
  appearance('Appearance', 'Preferences'),
  chat('Chat', 'Preferences'),
  diffs('Diffs & pull requests', 'Preferences'),
  shortcuts('Shortcuts', 'Preferences'),
  localModel('Local model', 'Preferences'),
  providers('Providers', 'Agents'),
  threads('Threads', 'Agents'),
  roles('Roles', 'Agents'),
  projects('Projects', 'Code'),
  sourceControl('Source control & issues', 'Code'),
  worktrees('Worktrees', 'Code'),
  agentHosts('Agent hosts', 'Connections'),
  labs('Labs', 'More'),
  archive('Archive', 'More'),
}

final _groups = [
  for (final heading in {for (final s in SettingsSection.values) s.group})
    (heading, SettingsSection.values.where((s) => s.group == heading).toList()),
];

const _automations = 'automations scheduled tasks';

Map<SettingsSection, List<SettingText>> get settingTexts => {
  SettingsSection.general: [
    ...notificationSettings().texts,
    ...workspaceTexts,
    if (checker.languages.isNotEmpty) spellingText,
    licensesText,
  ],
  SettingsSection.appearance: appearanceSettings().texts,
  SettingsSection.localModel: localModelTexts,
  SettingsSection.providers: providersTexts,
  SettingsSection.threads: threadSettings().texts,
  SettingsSection.sourceControl: sourceControlSettings().texts,
  SettingsSection.chat: chatSettings().texts,
  SettingsSection.diffs: diffSettings.texts,
  SettingsSection.worktrees: worktreeSettings.texts,
  SettingsSection.projects: projectsTexts,
  SettingsSection.labs: labSettings.texts,
};

class const SettingsPage({
  super.key,
  required final ShortcutController shortcuts,
  required final SettingsSection section,
  required final ValueChanged<SettingsSection> onSection,
  required final VoidCallback onClose,
  final VoidCallback? onAutomations,
  required final ValueListenable<SaveFailure?> saveFailure,
  required final VoidCallback onDismissSaveFailure,
  final Finishing? finishing,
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
  final Widget? localModel,
}) extends StatefulWidget {
  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState() extends State<SettingsPage> with Owns {
  late final _focus = own(FocusNode(debugLabel: 'settings'));
  late final _search = own(TextEditingController());
  String _query = '';
  SettingText? _searched;
  var _listShown = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focus.requestFocus());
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
      ),
      null => null,
    },
    .shortcuts => ShortcutsPane(shortcuts: widget.shortcuts),
    .localModel => widget.localModel,
    .providers => widget.providers,
    .threads => widget.threads,
    .roles => widget.roles,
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
        for (final text in settingTexts[section] ?? const <SettingText>[])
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
    _showList(false);
    widget.onSection(section);
  }

  void _showList(bool shown) {
    if (_listShown == shown) return;
    setState(() => _listShown = shown);
    _focus.requestFocus();
  }

  Widget _navItem(SettingsSection section) {
    final ws = context.ws;
    return Shortcuts(
      shortcuts: activateKeys,
      child: InkButton(
        selected: widget.section == section,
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
    final moved = widget.onAutomations != null && _automations.contains(_query);
    if (found.isEmpty && !moved) {
      return Text(
        'No results',
        style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        for (final (title, under, open) in [
          for (final (title, section, setting) in found)
            (
              title,
              title == section.label ? null : section.label,
              () => _open(section, setting),
            ),
          if (moved) ('Automations', 'Opens the list', widget.onAutomations!),
        ])
          InkButton(
            onTap: open,
            child: Padding(
              padding: const .symmetric(vertical: WsMetrics.space2),
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(title),
                  if (under != null)
                    Text(
                      under,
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
    return CallbackShortcuts(
      bindings: {escapeKey: _escape},
      child: Focus(
        focusNode: _focus,
        child: LayoutBuilder(
          builder: (context, box) {
            final beside = box.maxWidth >= listBesideFrom;
            return Row(
              crossAxisAlignment: .stretch,
              children: [
                if (beside || _listShown) _nav(beside ? 200 : box.maxWidth),
                if (beside || !_listShown)
                  Expanded(child: _shownPage(narrow: !beside)),
              ],
            );
          },
        ),
      ),
    );
  }

  Widget _nav(double width) => Container(
    key: const Key('settings-nav'),
    width: width,
    padding: const .all(WsMetrics.space4),
    decoration: BoxDecoration(
      color: context.ws.subtle,
      border: Border(right: BorderSide(color: context.ws.border)),
    ),
    child: Material(
      type: .transparency,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          SearchField(
            field: const Key('settings-search'),
            hint: 'Search settings',
            controller: _search,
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
  );

  Widget _shownPage({required bool narrow}) => Column(
    crossAxisAlignment: .stretch,
    children: [
      if (narrow)
        Padding(
          padding: const .all(WsMetrics.space2),
          child: Align(
            alignment: .centerLeft,
            child: GhostButton(
              label: 'All settings',
              icon: LucideIcons.arrowLeft,
              focusable: true,
              onPressed: () => _showList(true),
            ),
          ),
        ),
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
          finishing: widget.finishing,
          child:
              _page(widget.section) ??
              ShortcutsPane(shortcuts: widget.shortcuts),
        ),
      ),
    ],
  );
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
          child: CloseArea(
            onClose: onClose,
            colour: Colors.black.withValues(alpha: 0.18),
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
