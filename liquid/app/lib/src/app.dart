import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'agent/chat_settings.dart';
import 'agent/layout_settings.dart';
import 'agent/session_card_settings.dart';
import 'agent/shell.dart';
import 'agent/system_keys.dart';
import 'agent_hosts/agent_hosts.dart';
import 'appearance.dart';
import 'capabilities/area_state.dart';
import 'capabilities/connected.dart';
import 'controls.dart';
import 'diff/diff_settings.dart';
import 'launch.dart';
import 'linux_scroll.dart';
import 'notifications/notification_settings.dart';
import 'settings_file.dart';
import 'settings_page.dart';
import 'shortcuts/shortcut_store.dart';
import 'app_locale.dart';
import 'theme/theme.dart';
import 'theme/glass.dart' show reduceMotion;
import 'workspace/workspace_state.dart';
import 'workspace/workspaces.dart';
import 'owns.dart';

Widget _motion(BuildContext context, Widget? child) => ValueListenableBuilder(
  valueListenable: reduceMotion,
  child: child,
  builder: (context, still, child) {
    final media = MediaQuery.of(context);
    return MediaQuery(
      data: still ? media.copyWith(disableAnimations: true) : media,
      child: child!,
    );
  },
);

class const OpeningLiquid(
  final Appearance chosen, {
  super.key,
  final String? problem,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: liquidTheme(.light, chosen.look),
    darkTheme: liquidTheme(.dark, chosen.look),
    themeMode: chosen.theme.mode,
    builder: _motion,
    home: Scaffold(
      body: Center(
        child: problem != null
            ? SingleChildScrollView(
                child: WarningNotice(problem!, danger: true),
              )
            : const IntrinsicWidth(
                child: LoadingRow(delay: Duration(milliseconds: 500)),
              ),
      ),
    ),
  );
}

class const LiquidApp({
  super.key,
  required final ValueListenable<Launch> launch,
  final ShortcutController? shortcuts,
  final DiffSettingsController? diffSettings,
  final ChatSettingsController? chatSettings,
  final NotificationSettingsController? notifications,
  final SessionCardSettingsController? cardSettings,
  final LayoutSettingsController? layout,
  final List<SavedSettings<Object?>> otherSettings = const [],
  final AppearanceController? appearance,
  final AgentHostsController? agentHosts,
  final WorkspaceState? workspace,
  final String? workspaceProblem,
  final Workspaces? workspaces,
}) extends StatefulWidget {
  @override
  State<LiquidApp> createState() => _LiquidAppState();
}

class _LiquidAppState() extends State<LiquidApp> with Owns {
  late final _settings = own(ValueNotifier<SettingsSection?>(null));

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
          scrollBehavior: const LiquidScrollBehavior(),
          theme: liquidTheme(.light, chosen.look),
          darkTheme: liquidTheme(.dark, chosen.look),
          themeMode: chosen.theme.mode,
          localizationsDelegates: const [
            EnglishNames(),
            ...GlobalMaterialLocalizations.delegates,
          ],
          supportedLocales: [
            const Locale('en'),
            for (final language in appLanguages)
              if (language != 'en') Locale(language),
          ],
          localeListResolutionCallback: (locales, _) => appLocale(locales),
          builder: (context, child) => DisplayFormats(
            appearance: chosen,
            child: UiScale(
              scale: chosen.textSize.scale,
              child: _motion(context, SystemKeys(child: child!)),
            ),
          ),
          home: ListenableBuilder(
            listenable: .merge([widget.workspaces]),
            builder: (context, _) => widget.workspaces?.switching ?? false
                ? const SizedBox.shrink()
                : _WorkspaceCapabilities(
                    key: ValueKey((current, widget.workspaces?.current)),
                    workspace: widget.workspaces?.current ?? widget.workspace,
                    hosts: widget.agentHosts,
                    folder: switch (widget.workspaces) {
                      final workspaces? => workspaces.selected?.dir ?? '',
                      null => 'Workspace',
                    },
                    openAgentHosts: () => _settings.value = .agentHosts,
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

class const _WorkspaceCapabilities({
  super.key,
  required final WorkspaceState? workspace,
  required final AgentHostsController? hosts,
  required final String folder,
  required final VoidCallback openAgentHosts,
  required final String Function(String? address) machineOf,
  required final Widget Function(CapabilitiesState? capabilities) builder,
}) extends StatefulWidget {
  @override
  State<_WorkspaceCapabilities> createState() => _WorkspaceCapabilitiesState();
}

class _WorkspaceCapabilitiesState() extends State<_WorkspaceCapabilities> {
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

  @override
  void dispose() {
    _connected?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(_connected?.state);
}
