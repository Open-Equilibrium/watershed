use super::versions::Manager;

pub(super) fn newer(manager: Manager, found: &str, than: &str) -> bool {
    match manager {
        Manager::Npm => npm(found) > npm(than),
        Manager::Uv => python(found) > python(than),
    }
}

fn number(text: &str) -> u64 {
    text.parse().unwrap_or(u64::MAX)
}

type Npm<'a> = (Vec<u64>, bool, Vec<(bool, u64, &'a str)>);

fn npm(version: &str) -> Npm<'_> {
    let (numbers, pre) = match version.split_once('-') {
        Some((numbers, pre)) => (numbers, Some(pre)),
        None => (version, None),
    };
    let pre = pre.into_iter().flat_map(|pre| pre.split('.'));
    let pre: Vec<_> = pre
        .map(|part| match part.parse() {
            Ok(number) => (false, number, ""),
            Err(_) => (true, 0, part),
        })
        .collect();
    (
        numbers.split('.').map(number).collect(),
        pre.is_empty(),
        pre,
    )
}

type Python = (Vec<u64>, (u8, u64), Option<u64>, u64);

fn python(version: &str) -> Python {
    const FINAL: u8 = 4;
    let (mut release, mut pre, mut post, mut dev) = (Vec::new(), None, None, None);
    for part in version.split('.') {
        if let Some(count) = part.strip_prefix("post") {
            post = Some(number(count));
        } else if let Some(count) = part.strip_prefix("dev") {
            dev = Some(number(count));
        } else if let Some((phase, (last, count))) = [(1, "a"), (2, "b"), (3, "rc")]
            .into_iter()
            .find_map(|(phase, word)| Some((phase, part.split_once(word)?)))
        {
            release.push(number(last));
            pre = Some((phase, number(count)));
        } else {
            release.push(number(part));
        }
    }
    while release.last() == Some(&0) {
        release.pop();
    }
    let only_dev = dev.is_some() && post.is_none();
    let phase = pre.unwrap_or(if only_dev { (0, 0) } else { (FINAL, 0) });
    (release, phase, post, dev.unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_newer_as_its_package_manager_orders_it() {
        let npm = [
            "1.0.0-0",
            "1.0.0-2",
            "1.0.0-10",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0",
            "1.2.0",
            "1.10.0",
        ];
        let python = [
            "1.dev1",
            "1a1",
            "1b1",
            "1b2",
            "1rc1",
            "1.0",
            "1.0.post1",
            "1.2",
            "1.10",
        ];
        for (manager, ordered) in [(Manager::Npm, &npm[..]), (Manager::Uv, &python[..])] {
            for (at, found) in ordered.iter().enumerate() {
                for (other, than) in ordered.iter().enumerate() {
                    assert_eq!(newer(manager, found, than), at > other, "{found} {than}");
                }
            }
        }
        assert!(!newer(Manager::Uv, "1.0.0", "1"));
    }
}
