use std::collections::BTreeMap;

use meta_harness_core::{
    ProviderLimits, TokenSplit, UsageBucket, UsageRead, UsageSummary, current_period, remote,
    visible_name,
};
use serde_json::{Value, json};

use crate::args::given;
use crate::pretty;
use crate::schedule::{now_ms, span};

const DAYS: u32 = 30;
const LONGEST: u32 = 366;

#[derive(Default)]
struct Used {
    tokens: TokenSplit,
    reasoning: u64,
    cost_usd: f64,
    unpriced: u64,
}

pub(crate) async fn metrics(host: &remote::Host, args: &[&str]) -> Result<String, String> {
    let given = given("meta metrics", args, &["--days"], &["--json"])?;
    let [] = given.words("takes no name")?;
    let days = match given.one("--days")? {
        Some(days) => days
            .parse()
            .ok()
            .filter(|days| (1..=LONGEST).contains(days))
            .ok_or_else(|| format!("{days:?} is no number of days from 1 to {LONGEST}."))?,
        None => DAYS,
    };
    let period = current_period(days)?;
    let (usage, limits) = tokio::try_join!(
        host.usage(&period, UsageRead::Complete),
        host.usage_limits(false)
    )?;
    if given.is("--json") {
        return pretty(&shape(&usage, &limits, days));
    }
    Ok(told(&usage, &limits, days, now_ms()))
}

fn by_model(buckets: &[UsageBucket]) -> BTreeMap<(&str, &str), Used> {
    let mut models: BTreeMap<_, Used> = BTreeMap::new();
    for bucket in buckets {
        let used = models
            .entry((bucket.provider.as_str(), bucket.model.as_str()))
            .or_default();
        used.tokens.uncached += bucket.split.uncached;
        used.tokens.cached += bucket.split.cached;
        used.tokens.cache_creation += bucket.split.cache_creation;
        used.tokens.output += bucket.split.output;
        used.reasoning += bucket.reasoning;
        used.cost_usd += bucket.cost_usd;
        used.unpriced += bucket.unpriced_records;
    }
    models
}

fn unread(usage: &UsageSummary) -> Vec<String> {
    let sources = usage.sources.iter().filter_map(|source| {
        let message = source.message.as_ref()?;
        Some(format!("{}: {message}", source.provider))
    });
    let access = usage.access_requests.iter().map(|asked| {
        let name = asked.name.as_ref().unwrap_or(&asked.instance);
        format!("{name}: Liquid asks whether its usage may be read")
    });
    let problem = usage.access_problem.iter().cloned();
    sources.chain(access).chain(problem).collect()
}

fn shape(usage: &UsageSummary, limits: &[ProviderLimits], days: u32) -> Value {
    let models = by_model(&usage.buckets);
    let models: Vec<_> = models
        .iter()
        .map(|((provider, model), used)| {
            json!({
                "provider": provider,
                "model": model,
                "tokens": used.tokens,
                "reasoning_tokens": used.reasoning,
                "cost_usd": used.cost_usd,
                "unpriced_records": used.unpriced,
            })
        })
        .collect();
    let limits: Vec<_> = limits
        .iter()
        .map(|limit| {
            let windows = limit.limits.windows.iter().map(|window| {
                json!({
                    "label": window.label,
                    "used_percent": window.used_percent,
                    "resets_at_ms": window.resets_at_ms,
                })
            });
            json!({
                "instance": limit.account.instance,
                "provider": limit.provider,
                "notice": limit.limits.notice,
                "windows": windows.collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "days": days,
        "read_at_ms": usage.read_at_ms,
        "models": models,
        "limits": limits,
        "unread": unread(usage),
    })
}

fn told(usage: &UsageSummary, limits: &[ProviderLimits], days: u32, now: u64) -> String {
    let models = by_model(&usage.buckets);
    let mut lines = vec![format!(
        "Usage of the last {days} days: {:.2} USD at list prices",
        models.values().map(|used| used.cost_usd).sum::<f64>()
    )];
    for ((provider, model), used) in &models {
        let TokenSplit {
            uncached,
            cached,
            cache_creation,
            output,
        } = used.tokens;
        let unpriced = if used.unpriced > 0 {
            ", part of it without a price"
        } else {
            ""
        };
        lines.push(format!(
            "  {} {}: {} tokens in, {cached} from cache, {output} out, {:.2} USD{unpriced}",
            visible_name(provider),
            visible_name(model),
            uncached + cache_creation,
            used.cost_usd
        ));
    }
    for limit in limits {
        lines.push(visible_name(&limit.provider));
        lines.extend(
            limit
                .limits
                .notice
                .iter()
                .map(|notice| format!("  {}", visible_name(notice))),
        );
        lines.extend(limit.limits.windows.iter().map(|window| {
            let resets = window.resets_at_ms.map_or_else(String::new, |at| {
                format!(", resets in {}", span(at.saturating_sub(now)))
            });
            format!(
                "  {}: {}% left{resets}",
                visible_name(&window.label),
                window.remaining_percent
            )
        }));
    }
    let unread = unread(usage);
    if !unread.is_empty() {
        lines.push("Not counted".to_owned());
        lines.extend(
            unread
                .iter()
                .map(|line| format!("  {}", visible_name(line))),
        );
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use meta_harness_core::{LimitsAccount, UsageLimits, UsageWindow};

    use super::*;

    fn bucket(day: &str, cost_usd: f64) -> UsageBucket {
        UsageBucket {
            day: day.to_owned(),
            provider: "codex".to_owned(),
            model: "gpt-6.1".to_owned(),
            split: TokenSplit {
                uncached: 100,
                cached: 50,
                cache_creation: 10,
                output: 5,
            },
            cost_usd,
            ..UsageBucket::default()
        }
    }

    #[test]
    fn usage_adds_up_by_model_and_never_names_the_account() {
        let usage = UsageSummary {
            buckets: vec![bucket("2026-12-01", 0.5), bucket("2026-12-02", 1.0)],
            ..UsageSummary::default()
        };
        let limits = [ProviderLimits {
            provider: "Codex".to_owned(),
            limits: UsageLimits {
                windows: vec![UsageWindow {
                    label: "Weekly".to_owned(),
                    used_percent: 60.0,
                    remaining_percent: 40,
                    resets_at_ms: Some(60_000),
                    ..UsageWindow::default()
                }],
                ..UsageLimits::default()
            },
            account: LimitsAccount {
                instance: "codex".to_owned(),
                email: Some("person@example.invalid".to_owned()),
                credential_fingerprint: Some("f1ngerprint".to_owned()),
                ..LimitsAccount::default()
            },
            source: None,
        }];
        assert_eq!(
            told(&usage, &limits, 7, 0),
            "Usage of the last 7 days: 1.50 USD at list prices\n  codex gpt-6.1: 220 tokens in, \
             100 from cache, 10 out, 1.50 USD\nCodex\n  Weekly: 40% left, resets in 1m"
        );
        let shape = shape(&usage, &limits, 7);
        assert_eq!(shape["models"][0]["tokens"]["output"], 10);
        assert_eq!(shape["limits"][0]["windows"][0]["used_percent"], 60.0);
        let text = shape.to_string();
        assert!(!text.contains("person@") && !text.contains("f1ngerprint"));
    }
}
