//! Names used by settings, the theme service and both theme pickers.
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourFamily {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
}

impl ColourFamily {
    pub const ALL: [Self; 8] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
    ];

    fn names(self) -> [&'static str; 2] {
        match self {
            Self::Red => ["Red Light", "Red Dark"],
            Self::Orange => ["Orange Light", "Orange Dark"],
            Self::Yellow => ["Yellow Light", "Yellow Dark"],
            Self::Green => ["Green Light", "Green Dark"],
            Self::Teal => ["Teal Light", "Teal Dark"],
            Self::Blue => ["Blue Light", "Blue Dark"],
            Self::Purple => ["Purple Light", "Purple Dark"],
            Self::Pink => ["Pink Light", "Pink Dark"],
        }
    }

    pub fn pair(self) -> [ThemePreset; 2] {
        [false, true].map(|dark| ThemePreset::Colour { family: self, dark })
    }
}

/// Built-in theme presets
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePreset {
    Light,
    Dark,
    SolarizedLight,
    SolarizedDark,
    Nord,
    Dracula,
    HighContrast,
    Sepia,
    Colour { family: ColourFamily, dark: bool },
}

impl ThemePreset {
    pub const CLASSIC_ROWS: [[Self; 2]; 4] = [
        [Self::Light, Self::Dark],
        [Self::SolarizedLight, Self::SolarizedDark],
        [Self::Nord, Self::Dracula],
        [Self::HighContrast, Self::Sepia],
    ];

    pub fn all() -> &'static [Self] {
        static ALL: LazyLock<Vec<ThemePreset>> = LazyLock::new(|| {
            ThemePreset::CLASSIC_ROWS
                .into_iter()
                .flatten()
                .chain(ColourFamily::ALL.into_iter().flat_map(ColourFamily::pair))
                .collect()
        });
        ALL.as_slice()
    }

    /// Get the display name for this preset
    pub fn name(&self) -> &'static str {
        match self {
            ThemePreset::Light => "Light",
            ThemePreset::Dark => "Dark",
            ThemePreset::SolarizedLight => "Solarized Light",
            ThemePreset::SolarizedDark => "Solarized Dark",
            ThemePreset::Nord => "Nord",
            ThemePreset::Dracula => "Dracula",
            ThemePreset::HighContrast => "High Contrast",
            ThemePreset::Sepia => "Sepia",
            ThemePreset::Colour { family, dark } => family.names()[usize::from(*dark)],
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::all()
            .iter()
            .copied()
            .find(|p| p.name().eq_ignore_ascii_case(name))
    }

    /// Follow system brightness without losing a selected colour family.
    pub fn for_system(name: &str, dark: bool) -> Self {
        match Self::from_name(name) {
            Some(Self::Colour { family, .. }) => Self::Colour { family, dark },
            _ if dark => Self::Dark,
            _ => Self::Light,
        }
    }
}
