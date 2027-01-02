use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Field, FieldKind, FoundKind, NumberFormat, NumberStyle, database};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddressKind {
    Url,
    Email,
    Phone,
}

pub(crate) const LONGEST_ADDRESS: usize = 2048;

impl AddressKind {
    fn name(self) -> &'static str {
        match self {
            Self::Url => "url",
            Self::Email => "email",
            Self::Phone => "phone",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Url => "URL",
            Self::Email => "Email",
            Self::Phone => "Phone",
        }
    }

    pub(crate) fn guessed(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.len() > LONGEST_ADDRESS || text.contains(char::is_whitespace) {
            return None;
        }
        if is_url(text) {
            return Some(Self::Url);
        }
        is_email(text).then_some(Self::Email)
    }
}

pub(crate) fn on_the_web(text: &str) -> Option<&str> {
    ["https://", "http://"].into_iter().find_map(|scheme| {
        let (prefix, rest) = text.split_at_checked(scheme.len())?;
        prefix.eq_ignore_ascii_case(scheme).then_some(rest)
    })
}

pub(crate) fn is_web_address(text: &str) -> bool {
    let rest = on_the_web(text);
    let hosted = rest.is_some_and(|rest| !rest.starts_with(['/', '\\']));
    hosted && Url::parse(text).is_ok()
}

fn is_url(text: &str) -> bool {
    is_web_address(text)
        || Url::parse(&format!("https://{text}")).is_ok_and(|url| {
            let host = url.host_str().unwrap_or_default();
            url.username().is_empty() && host.starts_with("www.") && is_domain(host)
        })
}

fn is_email(text: &str) -> bool {
    let named = text.split_once('@');
    named.is_some_and(|(name, domain)| {
        let signs = ['<', '>', '(', ')', ',', ';', ':', '"', '/', '\\'];
        !name.is_empty() && !name.contains(signs) && is_domain(domain)
    })
}

fn is_domain(text: &str) -> bool {
    let labels: Vec<&str> = text.split('.').collect();
    let fits = |label: &&str| {
        let letters = label.chars().all(|it| it.is_alphanumeric() || it == '-');
        !label.is_empty() && letters
    };
    let last = labels.last().filter(|last| last.chars().count() > 1);
    let named = last.is_some_and(|last| !last.chars().all(|it| it.is_ascii_digit()));
    labels.len() > 1 && named && labels.iter().all(fits)
}

impl NumberFormat {
    pub fn address(&self) -> Option<AddressKind> {
        match self.style {
            NumberStyle::Address(address) => Some(address),
            _ => None,
        }
    }

    pub fn of_address(address: AddressKind) -> Self {
        Self {
            style: NumberStyle::Address(address),
            ..Self::default()
        }
    }

    pub(crate) fn fitting(self, kind: FieldKind) -> Self {
        match self.address() {
            Some(_) if kind != FieldKind::Text => Self::default(),
            _ => self,
        }
    }
}

fn kind_name(kind: FieldKind, format: &NumberFormat) -> &'static str {
    let address = format.address();
    address.map_or_else(|| kind.word(), AddressKind::name)
}

impl FoundKind {
    pub(crate) fn kind_name(&self) -> &'static str {
        kind_name(self.kind, &self.format)
    }
}

impl Field {
    pub(crate) fn kind_name(&self) -> &'static str {
        kind_name(self.kind, &self.format)
    }

    pub(crate) fn kind_label(&self) -> String {
        let address = self.format.address();
        address.map_or_else(|| database::kind_label(self.kind), |it| it.label().into())
    }
}
