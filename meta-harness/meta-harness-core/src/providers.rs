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
