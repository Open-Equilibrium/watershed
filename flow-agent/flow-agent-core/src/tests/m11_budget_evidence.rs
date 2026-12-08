#[cfg(target_os = "linux")]
use crate::runtime::m11_budget_evidence::{M11BudgetWorkloadId, validate_m11_rss_measurement};

#[cfg(target_os = "linux")]
#[test]
fn rss_fixture_rejects_missing_or_undetected_growth() {
    let fixture = M11BudgetWorkloadId::RssDetectionFixture;

    assert!(validate_m11_rss_measurement(fixture, None).is_err());
    assert!(validate_m11_rss_measurement(fixture, Some(3 * 1024 * 1024)).is_err());
    assert!(validate_m11_rss_measurement(fixture, Some(4 * 1024 * 1024)).is_ok());
    assert!(
        validate_m11_rss_measurement(M11BudgetWorkloadId::AuthoringInit, None).is_ok(),
        "RSS availability is required only for the Linux integrity fixture"
    );
}
