use crate::api::address::{BridgeUnread, BridgeWebAddress, web_address};

fn read(text: &str) -> Result<String, BridgeUnread> {
    let whole = |it: BridgeWebAddress| format!("{}|{}|{}", it.before, it.host, it.after);
    web_address(text.into()).map(whole)
}

#[test]
fn an_address_is_read_once_shown_whole_and_spelled_in_ascii() {
    for (given, wanted) in [
        ("https://example.com", "https://|example.com|/"),
        (" HTTP://EXAMPLE.com:80/a b ", "http://|example.com|/a%20b"),
        (
            "https://bücher.de/ü?q=ü#ü",
            "https://|xn--bcher-kva.de|/%C3%BC?q=%C3%BC#%C3%BC",
        ),
        ("https://B%C3%BCcher.de", "https://|xn--bcher-kva.de|/"),
        ("https://bu\u{308}cher.de", "https://|xn--bcher-kva.de|/"),
        ("https://ｅｘａｍｐｌｅ.com/", "https://|example.com|/"),
        (
            "https://例え.テスト:8443/",
            "https://|xn--r8jz45g.xn--zckzah|:8443/",
        ),
        (
            "https://bank.com:pw@evil.com/",
            "https://bank.com:pw@|evil.com|/",
        ),
        (
            "https://a@bank.com@evil.com/",
            "https://a%40bank.com@|evil.com|/",
        ),
        ("https://[::1]:80/", "https://|[::1]|:80/"),
        ("http://2130706433/", "http://|127.0.0.1|/"),
        ("https://a\u{200b}.com/", "https://|a.com|/"),
        ("https://a.com./", "https://|a.com.|/"),
        (
            "https://a.com/\u{202e}gnp.exe\n",
            "https://|a.com|/%E2%80%AEgnp.exe",
        ),
        (
            "https://a.com/?x=[1]&y=%zz|\\",
            "https://|a.com|/?x=%5B1%5D&y=%25zz%7C%5C",
        ),
        (
            "https://a.com/';open -a X;'",
            "https://|a.com|/';open%20-a%20X;'",
        ),
    ] {
        assert_eq!(read(given).as_deref(), Ok(wanted), "{given}");
        let whole = wanted.replace('|', "");
        assert_eq!(read(&whole).as_deref(), Ok(wanted), "{whole}");
    }
}

#[test]
fn an_address_that_could_mislead_or_reach_no_host_is_refused() {
    let long = format!("https://{}.de/", "ü".repeat(80));
    for given in [
        "https://",
        r"https://good.com\@evil.com/",
        "https:example.com",
        "https:///example.com",
        "https://a b.com/",
        "https://a\u{202e}b.com/",
        "https://a;b.com/",
        "https://a..com/",
        "https://-a.com/",
        "https://xn--a/",
        "https://a.com:99999/",
        &long,
    ] {
        assert_eq!(read(given), Err(BridgeUnread::Unreadable), "{given}");
    }
    for given in [
        "",
        "/a",
        "#c",
        "mailto:a@b.c",
        "file:///etc/passwd",
        "javascript:alert(1)",
    ] {
        assert_eq!(read(given), Err(BridgeUnread::NotWeb), "{given}");
    }
}
