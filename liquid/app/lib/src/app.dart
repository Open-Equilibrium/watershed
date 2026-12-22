import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'agent/chat_settings.dart';
import 'agent/layout_settings.dart';
import 'agent/session_card_settings.dart';
import 'agent/shell.dart';
import 'agent_hosts/agent_hosts.dart';
import 'appearance.dart';
import 'capabilities/area_state.dart';
import 'capabilities/connected.dart';
import 'diff/diff_settings.dart';
import 'launch.dart';
import 'notifications/notification_settings.dart';
import 'settings_file.dart';
import 'settings_page.dart';
import 'shortcuts/shortcut_store.dart';
import 'theme/theme.dart';
import 'workspace/workspace_state.dart';
import 'workspace/workspaces.dart';

final _languages = kMaterialSupportedLanguages.intersection(
  kCupertinoSupportedLanguages,
);

class LiquidApp extends StatefulWidget {
  const LiquidApp({
    super.key,
    required this.launch,
    this.shortcuts,
    this.diffSettings,
    this.chatSettings,
    this.notifications,
    this.cardSettings,
    this.layout,
    this.otherSettings = const [],
    this.appearance,
    this.agentHosts,
    this.workspace,
    this.workspaceProblem,
    this.workspaces,
  });

  final Workspaces? workspaces;

  final ValueListenable<Launch> launch;

  final WorkspaceState? workspace;
  final String? workspaceProblem;
  final ShortcutController? shortcuts;
  final DiffSettingsController? diffSettings;

  final ChatSettingsController? chatSettings;
  final NotificationSettingsController? notifications;
  final SessionCardSettingsController? cardSettings;
  final LayoutSettingsController? layout;
  final List<SavedSettings<Object?>> otherSettings;

  final AppearanceController? appearance;

  final AgentHostsController? agentHosts;

  @override
  State<LiquidApp> createState() => _LiquidAppState();
}

class _LiquidAppState extends State<LiquidApp> {
  final _settings = ValueNotifier<SettingsSection?>(null);

  @override
  void dispose() {
    _settings.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final appearance = widget.appearance ?? AppearanceController();
    return ValueListenableBuilder(
      valueListenable: appearance,
      builder: (context, chosen, _) => ValueListenableBuilder(
        valueListenable: widget.launch,
        builder: (context, current, _) => MaterialApp(
          title: 'Liquid',
          debugShowCheckedModeBanner: false,
          theme: liquidTheme(Brightness.light, chosen.look),
          darkTheme: liquidTheme(Brightness.dark, chosen.look),
          themeMode: chosen.theme.mode,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          supportedLocales: [
            const Locale('en'),
            for (final language in _languages)
              if (language != 'en') Locale(language),
          ],
          localeListResolutionCallback: (locales, _) =>
              locales
                  ?.where((locale) => _languages.contains(locale.languageCode))
                  .firstOrNull ??
              const Locale('en'),
          builder: (context, child) => DisplayFormats(
            appearance: chosen,
            child: UiScale(scale: chosen.textSize.scale, child: child!),
          ),
          home: ListenableBuilder(
            listenable: Listenable.merge([widget.workspaces]),
            builder: (context, _) => widget.workspaces?.switching ?? false
                ? const SizedBox.shrink()
                : _WorkspaceCapabilities(
                    key: ValueKey((current, widget.workspaces?.current)),
                    workspace: widget.workspaces?.current ?? widget.workspace,
                    hosts: widget.agentHosts,
                    folder: switch (widget.workspaces) {
                      final workspaces? =>
                        workspaces.entries[workspaces.at].dir,
                      null => 'Workspace',
                    },
                    openAgentHosts: () =>
                        _settings.value = SettingsSection.agentHosts,
                    machineOf: (address) =>
                        current.state.machineOf(address) ?? 'server',
                    builder: (capabilities) => AgentShell(
                      state: current.state,
                      workspace: widget.workspaces?.current ?? widget.workspace,
                      workspaceProblem:
                          widget.workspaces?.problem ?? widget.workspaceProblem,
                      workspaces: widget.workspaces,
                      agentProblem: current.problem,
                      shortcuts: widget.shortcuts,
                      diffSettings: widget.diffSettings,
                      chatSettings: widget.chatSettings,
                      notifications: widget.notifications,
                      cardSettings: widget.cardSettings,
                      layout: widget.layout,
                      otherSettings: widget.otherSettings,
                      appearance: appearance,
                      agentHosts: widget.agentHosts,
                      capabilities: capabilities,
                      settings: _settings,
                    ),
                  ),
          ),
        ),
      ),
    );
  }
}

class _WorkspaceCapabilities extends StatefulWidget {
  const _WorkspaceCapabilities({
    super.key,
    required this.workspace,
    required this.hosts,
    required this.folder,
    required this.openAgentHosts,
    required this.machineOf,
    required this.builder,
  });

  final WorkspaceState? workspace;
  final AgentHostsController? hosts;
  final String folder;
  final VoidCallback openAgentHosts;
  final String Function(String? address) machineOf;
  final Widget Function(CapabilitiesState? capabilities) builder;

  @override
  State<_WorkspaceCapabilities> createState() => _WorkspaceCapabilitiesState();
}

class _WorkspaceCapabilitiesState extends State<_WorkspaceCapabilities> {
  late final _connected = switch ((widget.workspace, widget.hosts)) {
    (final workspace?, final hosts?) => ConnectedCapabilities(
      workspace: workspace,
      hosts: hosts,
      folder: widget.folder,
      openAgentHosts: widget.openAgentHosts,
      machineOf: widget.machineOf,
    ),
    _ => null,
  };

  late final _plain = switch ((_connected, widget.workspace)) {
    (null, final workspace?) => CapabilitiesState(
      workspace.workspace,
      workspace,
    ),
    _ => null,
  };

  @override
  void dispose() {
    _connected?.dispose();
    _plain?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      widget.builder(_connected?.state ?? _plain);
}
