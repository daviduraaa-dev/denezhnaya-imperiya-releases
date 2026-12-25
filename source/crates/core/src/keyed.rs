//! Перечисление, у которого каждому варианту сразу даны ключ и данные: рассинхронизировать их нельзя.

macro_rules! keyed_table {
    (
        $(#[$meta:meta])*
        pub enum $name:ident: $def:ty {
            $($variant:ident = $key:literal => $value:expr,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u8)]
        pub enum $name {
            $($variant,)*
        }

        impl $name {
            /// Все варианты по порядку номеров.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];
            pub const COUNT: usize = Self::ALL.len();

            /// Номер для плотных массивов.
            pub const fn index(self) -> usize {
                self as usize
            }

            pub fn from_index(index: usize) -> Option<Self> {
                Self::ALL.get(index).copied()
            }

            /// Постоянное имя: сохранения и эталоны.
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key,)*
                }
            }

            pub fn from_key(key: &str) -> Option<Self> {
                match key {
                    $($key => Some(Self::$variant),)*
                    _ => None,
                }
            }

            /// Неизменяемые данные варианта.
            pub const fn def(self) -> &'static $def {
                static DEFS: [$def; $name::COUNT] = [$($value,)*];
                &DEFS[self as usize]
            }
        }
    };
}
