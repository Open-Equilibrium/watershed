use meta_harness_core::{visible, visible_lines, visible_name};

pub(super) trait Visible: Sized {
    fn each(self, show: fn(&str) -> String) -> Self;

    fn text(self) -> Self {
        self.each(visible)
    }

    fn lines(self) -> Self {
        self.each(visible_lines)
    }

    fn name(self) -> Self {
        self.each(visible_name)
    }
}

impl Visible for String {
    fn each(self, show: fn(&str) -> String) -> Self {
        show(&self)
    }
}

impl Visible for Option<String> {
    fn each(self, show: fn(&str) -> String) -> Self {
        self.map(|text| show(&text))
    }
}

impl Visible for Vec<String> {
    fn each(self, show: fn(&str) -> String) -> Self {
        self.iter().map(|text| show(text)).collect()
    }
}
