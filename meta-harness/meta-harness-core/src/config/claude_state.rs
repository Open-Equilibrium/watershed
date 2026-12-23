use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value};

const MOST_READ: u64 = 4 * 1024 * 1024;

const KNOWN: [&str; 152] = [
    "additionalModelCostsCache",
    "additionalModelOptionsCache",
    "agentPushNotifEnabled",
    "appleTerminalBackupPath",
    "appleTerminalSetupInProgress",
    "autoCompactEnabled",
    "autoConnectIde",
    "autoInstallIdeExtension",
    "autoPermissionsNotificationCount",
    "autoScrollEnabled",
    "autoUpdates",
    "autoUpdatesProtectedForNative",
    "autocheckpointingEnabled",
    "bedrockDeclinedUpgrades",
    "bridgeOauthDeadExpiresAt",
    "bridgeOauthDeadFailCount",
    "briefTranscript",
    "btwUseCount",
    "bypassPermissionsModeAccepted",
    "cachedChangelog",
    "cachedChromeExtensionInstalled",
    "cachedDynamicConfigs",
    "cachedExtraUsageDisabledReason",
    "cachedGrowthBookFeatures",
    "cachedStatsigGates",
    "changelogLastFetched",
    "checkpointingShadowRepos",
    "chromeExtension",
    "claudeAiMcpEverConnected",
    "claudeCodeFirstTokenDate",
    "claudeCodeHints",
    "claudeInChromeDefaultEnabled",
    "clientDataCache",
    "companion",
    "companionMuted",
    "copyFullResponse",
    "copyOnSelect",
    "customApiKeyResponses",
    "deepLinkTerminal",
    "desktopUpsellDismissed",
    "desktopUpsellSeenCount",
    "diffTool",
    "editorMode",
    "effortCalloutDismissed",
    "effortCalloutV2Dismissed",
    "externalEditorContext",
    "favoritePlugins",
    "feedbackSurveyState",
    "fileCheckpointingEnabled",
    "firstStartTime",
    "firstStartVersion",
    "fullscreenUpsellSeenCount",
    "githubActionSetupCount",
    "githubRepoPaths",
    "groveConfigCache",
    "hasAcknowledgedCostThreshold",
    "hasAvailableSubscription",
    "hasCompletedClaudeInChromeOnboarding",
    "hasCompletedOnboarding",
    "hasIdeAutoConnectDialogBeenShown",
    "hasIdeOnboardingBeenShown",
    "hasResetAutoModeOptInForDefaultOffer",
    "hasSeenTasksHint",
    "hasSeenUltraplanTerms",
    "hasSeenUltrareviewTerms",
    "hasUsedBackgroundTask",
    "hasUsedBackslashReturn",
    "hasUsedStash",
    "hasVisitedExtraUsage",
    "hasVisitedPasses",
    "hatchedAt",
    "ideHintShownCount",
    "idleReturnDismissed",
    "inputNeededNotifEnabled",
    "installMethod",
    "iterm2BackupPath",
    "iterm2It2SetupComplete",
    "iterm2SetupInProgress",
    "lastOnboardingVersion",
    "lastPlanModeUse",
    "lastReleaseNotesSeen",
    "lastShownEmergencyTip",
    "legacyOpusMigrationTimestamp",
    "loopAutoEnabled",
    "lspRecommendationDisabled",
    "lspRecommendationIgnoredCount",
    "lspRecommendationNeverPlugins",
    "machineID",
    "memoryUsageCount",
    "messageIdleNotifThresholdMs",
    "metricsStatusCache",
    "migrationVersion",
    "numStartups",
    "oauthAccount",
    "officialMarketplaceAutoInstallAttempted",
    "officialMarketplaceAutoInstallFailReason",
    "officialMarketplaceAutoInstallLastAttemptTime",
    "officialMarketplaceAutoInstallNextRetryTime",
    "officialMarketplaceAutoInstallRetryCount",
    "officialMarketplaceAutoInstalled",
    "optionAsMetaKeyInstalled",
    "opus1mMergeNoticeSeenCount",
    "opus47LaunchSeenCount",
    "opusProMigrationComplete",
    "opusProMigrationTimestamp",
    "overageCreditGrantCache",
    "overageCreditUpsellSeenCount",
    "passesEligibilityCache",
    "passesLastSeenRemaining",
    "passesUpsellSeenCount",
    "penguinModeOrgEnabled",
    "permissionExplainerEnabled",
    "pluginUsage",
    "powerupsUnlocked",
    "prStatusFooterEnabled",
    "preferTmuxOverIterm2",
    "preferredNotifChannel",
    "promptQueueUseCount",
    "queuedCommandUpHintCount",
    "remoteControlAtStartup",
    "remoteDialogSeen",
    "replBridgeEnabled",
    "respectGitignore",
    "resumeReturnDismissed",
    "seenNotifications",
    "shiftEnterKeyBindingInstalled",
    "showExpandedTodos",
    "showSpinnerTree",
    "showStatusInTerminalTab",
    "showTurnDuration",
    "skillUsage",
    "slackAppInstallCount",
    "sonnet1m45MigrationComplete",
    "sonnet45To46MigrationTimestamp",
    "startupPrefetchedAt",
    "subscriptionNoticeCount",
    "taskCompleteNotifEnabled",
    "teammateDefaultModel",
    "teammateMode",
    "terminalProgressBarEnabled",
    "theme",
    "tipsHistory",
    "todoFeatureEnabled",
    "transcriptShareDismissed",
    "unpinOpus47LaunchEffort",
    "userID",
    "verbose",
    "vertexDeclinedUpgrades",
    "voiceFooterHintSeenCount",
    "voiceLangHintLastLanguage",
    "voiceLangHintShownCount",
    "voiceNoticeSeenCount",
];

const KNOWN_IN_PROJECT: [&str; 33] = [
    "activeWorktreeSession",
    "allowedTools",
    "disabledMcpServers",
    "disabledMcpjsonServers",
    "enableAllProjectMcpServers",
    "enabledMcpServers",
    "enabledMcpjsonServers",
    "exampleFiles",
    "exampleFilesGeneratedAt",
    "hasClaudeMdExternalIncludesApproved",
    "hasCompletedProjectOnboarding",
    "hasTrustDialogAccepted",
    "history",
    "lastAPIDuration",
    "lastAPIDurationWithoutRetries",
    "lastCost",
    "lastDuration",
    "lastFpsAverage",
    "lastFpsLow1Pct",
    "lastGracefulShutdown",
    "lastLinesAdded",
    "lastLinesRemoved",
    "lastModelUsage",
    "lastSessionId",
    "lastSessionMetrics",
    "lastToolDuration",
    "lastTotalCacheCreationInputTokens",
    "lastTotalCacheReadInputTokens",
    "lastTotalInputTokens",
    "lastTotalOutputTokens",
    "lastTotalWebSearchRequests",
    "mcpContextUris",
    "projectOnboardingSeenCount",
];

pub(super) fn is_state_file(name: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    match name.strip_prefix(".claude.json") {
        None => false,
        Some("" | ".backup") => true,
        Some(rest) => rest.strip_prefix(".backup.").is_some_and(digits),
    }
}

pub(super) fn holds_only_known_state(file: &Path) -> bool {
    match read(file) {
        Some(Value::Object(state)) => is_known(&state),
        _ => false,
    }
}

fn read(file: &Path) -> Option<Value> {
    let mut text = Vec::new();
    let file = std::fs::File::open(file).ok()?;
    file.take(MOST_READ + 1).read_to_end(&mut text).ok()?;
    if text.len() as u64 > MOST_READ {
        return None;
    }
    serde_json::from_slice(&text).ok()
}

fn is_known(state: &Map<String, Value>) -> bool {
    state.iter().all(|(name, value)| match name.as_str() {
        "env" | "mcpServers" => is_empty(value),
        "projects" => value
            .as_object()
            .is_some_and(|projects| projects.values().all(is_known_project)),
        name => KNOWN.contains(&name),
    })
}

fn is_known_project(project: &Value) -> bool {
    let known = |(name, value): (&String, &Value)| match name.as_str() {
        "mcpServers" => is_empty(value),
        name => KNOWN_IN_PROJECT.contains(&name),
    };
    project
        .as_object()
        .is_some_and(|held| held.iter().all(known))
}

fn is_empty(value: &Value) -> bool {
    value.as_object().is_some_and(Map::is_empty)
}
