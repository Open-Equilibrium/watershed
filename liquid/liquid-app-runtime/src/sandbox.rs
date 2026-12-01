pub const SEATBELT_PROFILE: &str = "(version 1)\n(deny default)\n(allow process-exec (literal (param \"WORKER\")))\n(allow sysctl-read)\n(allow file-read* (literal \"/\") (literal (param \"WORKER\")) (subpath \"/System\") (subpath \"/usr/lib\"))\n(allow file-map-executable (subpath \"/System\") (subpath \"/usr/lib\"))\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confinement {
    Seatbelt,
    UnconfinedForTests,
}

impl Confinement {
    pub fn token(self) -> &'static str {
        match self {
            Self::Seatbelt => "seatbelt",
            Self::UnconfinedForTests => "unconfined-for-tests",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "seatbelt" => Some(Self::Seatbelt),
            "unconfined-for-tests" => Some(Self::UnconfinedForTests),
            _ => None,
        }
    }
}
