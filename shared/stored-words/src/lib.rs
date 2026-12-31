#[macro_export]
macro_rules! stored_words {
    ($(#[$about:meta])* $seen:vis enum $kind:ident {
        $($(#[$note:meta])* $variant:ident = $word:literal,)+
    }) => {
        $(#[$about])*
        $seen enum $kind {
            $($(#[$note])* $variant,)+
        }

        impl $kind {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub const fn word(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }

            pub fn of(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|kind| kind.word() == word)
            }
        }
    };
}
