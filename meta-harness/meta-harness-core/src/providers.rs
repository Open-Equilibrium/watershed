pub struct KnownProvider {
    pub driver: &'static str,
    pub name: &'static str,
    pub usage: Option<&'static str>,
}

const fn provider(
    driver: &'static str,
    name: &'static str,
    usage: Option<&'static str>,
) -> KnownProvider {
    KnownProvider {
        driver,
        name,
        usage,
    }
}

pub const PROVIDERS: [KnownProvider; 11] = [
    provider("codex", "Codex", Some("codex")),
    provider("claudeAgent", "Claude Code", Some("claude")),
    provider("grok", "Grok", Some("grok")),
    provider("cursor", "Grok Build", Some("cursor")),
    provider("opencode", "OpenCode", Some("opencode")),
    provider("antigravity", "Antigravity", Some("antigravity")),
    provider("pi", "Pi", Some("pi")),
    provider("muse", "Muse Code", Some("muse")),
    provider("fx", "fx", None),
    provider("kiro", "Kiro", None),
    provider("acpRegistry", "ACP Registry", None),
];

pub(crate) fn driver_name(driver: &str) -> &str {
    PROVIDERS
        .iter()
        .find(|provider| provider.driver == driver)
        .map_or(driver, |provider| provider.name)
}

pub struct NamedWindow {
    pub driver: &'static str,
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const NAMED_WINDOWS: [NamedWindow; 3] = [
    NamedWindow {
        driver: "cursor",
        id: "totalPercentUsed",
        label: "Overall",
        description: "All usage on your plan this billing cycle.",
    },
    NamedWindow {
        driver: "cursor",
        id: "autoPercentUsed",
        label: "Cursor Models",
        description: "Grok, Composer, and Auto use this allowance.",
    },
    NamedWindow {
        driver: "cursor",
        id: "apiPercentUsed",
        label: "Other Models",
        description: "Usage allowance for third-party models such as Claude, GPT, and Gemini.",
    },
];

const CODEX_WINDOWS: &[&str] = &["session", "weekly"];
const CLAUDE_WINDOWS: &[&str] = &["session"];

const PLAN_CAPACITIES: [(&str, &[&str], &str, u32); 6] = [
    ("codex", CODEX_WINDOWS, "ChatGPT Plus Subscription", 1),
    ("codex", CODEX_WINDOWS, "ChatGPT Pro 100 Subscription", 5),
    ("codex", CODEX_WINDOWS, "ChatGPT Pro 200 Subscription", 20),
    ("claudeAgent", CLAUDE_WINDOWS, "Pro", 1),
    ("claudeAgent", CLAUDE_WINDOWS, "Max", 5),
    ("claudeAgent", CLAUDE_WINDOWS, "Ultra", 20),
];

#[must_use]
pub fn plan_capacity(driver: &str, window: &str, plan: &str) -> Option<u32> {
    PLAN_CAPACITIES
        .iter()
        .find(|(of, windows, name, _)| *of == driver && windows.contains(&window) && *name == plan)
        .map(|(.., capacity)| *capacity)
}
