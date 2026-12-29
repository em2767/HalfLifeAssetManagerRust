//! Studio model engine/compiler variant detection.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StudioModelType {
    #[default]
    HalfLife,
    SvenCoop,
    XashLegacy,
    Xash,
}

impl StudioModelType {
    #[inline]
    pub const fn is_xash(self) -> bool {
        matches!(self, Self::XashLegacy | Self::Xash)
    }

    #[inline]
    pub const fn display_name(self) -> Option<&'static str> {
        match self {
            Self::HalfLife => None,
            Self::SvenCoop => Some("Sven Co-op"),
            Self::XashLegacy => Some("Xash Legacy"),
            Self::Xash => Some("Xash"),
        }
    }
}
