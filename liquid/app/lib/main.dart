import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'src/agent/issue_views.dart';
import 'src/agent/layout_settings.dart';
import 'src/agent/usage_preferences.dart';
import 'src/browser/browser_capture.dart';
import 'src/browser/browser_history.dart';
import 'src/browser/browser_profiles.dart';
import 'src/whiteboard/board_controller.dart';
import 'src/workspace/moved_rows_notice.dart';
import 'src/workspace/render/render_app.dart';
import 'src/workspace/workspaces.dart';
import 'src/agent_hosts/agent_hosts.dart';
import 'src/app.dart';
import 'src/appearance.dart';
import 'src/diff/diff_settings.dart';
import 'src/agent/chat_settings.dart';
import 'src/agent/session_card_settings.dart';
import 'src/launch.dart';
import 'src/links/incoming_links.dart';
import 'src/notifications/notification_settings.dart';
import 'src/notifications/system_notifications.dart';
import 'src/session/other_git_hosts.dart';
import 'src/session/private_text.dart';
import 'src/session/projects.dart';
import 'src/session/sidebar_settings.dart';
import 'src/rust/api/private_text.dart';
import 'src/rust/frb_generated.dart';
import 'src/settings_file.dart';
import 'src/shortcuts/key_log.dart';
import 'src/shortcuts/shortcut_store.dart';
import 'src/theme/glass.dart';

Future<void> main(List<String> args) async {
  if (args.contains(renderFlag)) return renderApp();
  WidgetsFlutterBinding.ensureInitialized();
  logKeysIfAsked(Platform.environment);
  unawaited(watchAccessibility());
  final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
  await RustLib.init(
    externalLibrary: .open(
      Platform.isMacOS
          ? '@executable_path/../Frameworks/$stem.framework/$stem'
          : 'lib$stem.so',
    ),
  );
  final settings = settingsDirectory(
    Platform.environment,
    defaultTargetPlatform,
  );
  final agentHostsFile = SettingsFile(File('$settings/agent_hosts.json'));
  final agentHosts = await AgentHostsSettings.load(agentHostsFile);
  final projects = await ProjectList.load(
    SettingsFile(File('$settings/projects.json')),
    first: launchProject(Platform.environment),
  );
  final chatSettings = await ChatSettingsController.load(
    SettingsFile(File('$settings/chat.json')),
  );
  final otherGitHosts = await OtherGitHosts.load(
    SettingsFile(File('$settings/git_hosts.json')),
  );
  final sidebar = await SidebarSettingsController.load(
    SettingsFile(File('$settings/sidebar.json')),
  );
  final notifications = await NotificationSettingsController.load(
    SettingsFile(File('$settings/notifications.json')),
    ChannelNotifications(),
  );
  final privateText = PrivateText(
    () => LiquidPrivateText.open(dir: '$settings/private-text'),
    plainComments: File('$settings/pull_request_drafts.json'),
  );
  final launch = launchFromEnvironment(
    Platform.environment,
    startAddress: agentHosts.activeAddress,
    projects: projects,
    chatSettings: chatSettings,
    otherGitHosts: otherGitHosts,
    sidebar: sidebar,
    privateText: privateText,
  );
  if (launch.problem case final problem?) stderr.writeln('Liquid: $problem');
  final links = RustAgentHostLinks(launch.state, Platform.environment);
  unawaited(links.connect(null));
  for (final host in agentHosts.hosts) {
    unawaited(links.connect(host.address));
  }
  AppLifecycleListener(onResume: links.retryAll);
  const MethodChannel('liquid/network')
      .setMethodCallHandler((_) async => links.networkChanged());
  followIncomingLinks().ignore();
  final workspaces = await Workspaces.load(
    settings,
    (dir) => openWorkspace(dir, show: false),
    file: SettingsFile(File('$settings/workspaces.json')),
  );
  final inkFile = SettingsFile(File('$settings/whiteboard.json'));
  final inks = SavedSettings<Map<String, Object?>>(
    await inkFile.load() ?? const {},
    inkFile.save,
    'the Whiteboard colors',
  );
  boardTools
    ..restore(inks.value)
    ..saveTo = inks.change;
  final issueViewsFile = SettingsFile(File('$settings/issue_views.json'));
  final issueViewsSaved = SavedSettings<Map<String, Object?>>(
    await issueViewsFile.load() ?? const {},
    issueViewsFile.save,
    'the saved issue views',
  );
  issueViews
    ..restore(issueViewsSaved.value)
    ..saveTo = issueViewsSaved.change;
  final usageFile = SettingsFile(File('$settings/usage.json'));
  final usageSaved = SavedSettings<Map<String, Object?>>(
    await usageFile.load() ?? const {},
    usageFile.save,
    'the Usage page choices',
  );
  usagePreferences
    ..restore(usageSaved.value)
    ..saveTo = usageSaved.change;
  final movedRowsFile = SettingsFile(File('$settings/moved_rows.json'));
  final movedRowsSaved = SavedSettings<Map<String, Object?>>(
    await movedRowsFile.load() ?? const {},
    movedRowsFile.save,
    'the repository notice',
  );
  movedRowsNotice
    ..restore(movedRowsSaved.value)
    ..saveTo = movedRowsSaved.change;
  final browserFile = SettingsFile(File('$settings/browser_history.json'));
  final browserSaved = SavedSettings<Map<String, Object?>>(
    await browserFile.load() ?? const {},
    browserFile.save,
    'the recently used pages',
  );
  chatSettings.keepBrowserPermissions();
  unawaited(
    BrowserProfileData.start(
      chatSettings.value.browser.profiles,
      (id) =>
          chatSettings.changeBrowserProfiles((profiles) => profiles.gone(id)),
    ),
  );
  browserHistories
    ..restore(browserSaved.value)
    ..saveTo = browserSaved.change;
  unawaited(privateText.load());
  browserArtifactsDir = '$settings/browser-artifacts';
  final surface = ValueNotifier(launch);
  late final AgentHostsController hosts;
  hosts = AgentHostsController(
    settings: agentHosts,
    bridge: RustAgentHostBridge(
      home: Platform.environment['META_HARNESS_HOME'],
    ),
    save: (next) => agentHostsFile.save(next.toJson()),
    links: links,
    workspaces: () => followable(workspaces, hosts.value.areas),
  );
  launch.state.hostPins.follow(hosts);
  runApp(
    LiquidApp(
      launch: surface,
      workspaces: workspaces,
      shortcuts: await ShortcutController.load(
        ShortcutStore(File('$settings/shortcuts.json')),
        const ChannelLiquidKeyHost(),
      ),
      chatSettings: chatSettings,
      notifications: notifications,
      diffSettings: await DiffSettingsController.load(
        SettingsFile(File('$settings/diff.json')),
      ),
      cardSettings: await SessionCardSettingsController.load(
        SettingsFile(File('$settings/session_card.json')),
      ),
      layout: await LayoutSettingsController.load(
        SettingsFile(File('$settings/layout.json')),
      ),
      appearance: await AppearanceController.load(
        SettingsFile(File('$settings/appearance.json')),
      ),
      otherSettings: [
        inks,
        issueViewsSaved,
        usageSaved,
        browserSaved,
        ...privateText.settings,
        movedRowsSaved,
        otherGitHosts,
        sidebar,
      ],
      agentHosts: hosts,
    ),
  );
}
