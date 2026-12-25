use std::collections::BTreeMap;

const MAX_PATH: usize = 255;

fn is_path(path: &str) -> bool {
    let fits = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    path.len() <= MAX_PATH && path.split('/').all(fits)
}

#[derive(Default)]
pub struct Paths(BTreeMap<String, String>);

impl Paths {
    pub fn of<'a>(held: impl IntoIterator<Item = &'a str>) -> Self {
        let held = held.into_iter();
        Self(
            held.map(|path| (path.to_ascii_lowercase(), path.to_owned()))
                .collect(),
        )
    }

    fn clash(&self, folded: &str) -> Option<&String> {
        let folders = folded.match_indices('/').map(|(end, _)| &folded[..end]);
        let mut above = std::iter::once(folded).chain(folders);
        let within = format!("{folded}/");
        above.find_map(|path| self.0.get(path)).or_else(|| {
            let (path, held) = self.0.range(within.clone()..).next()?;
            path.starts_with(&within).then_some(held)
        })
    }

    pub fn add(&mut self, path: &str) -> Result<(), String> {
        if !is_path(path) {
            return Err(format!(
                "The skill path {path:?} must be relative, of letters, digits, -, _ and ., without \
                 empty or hidden parts or a dot at the end of a name."
            ));
        }
        let folded = path.to_ascii_lowercase();
        if let Some(other) = self.clash(&folded) {
            return Err(format!(
                "The skill paths {other} and {path} clash: they are the same but for case, or one \
                 names the other's folder."
            ));
        }
        self.0.insert(folded, path.to_owned());
        Ok(())
    }
}
