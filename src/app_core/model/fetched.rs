//! Something that is read from Zalo while the page or window that shows it is open.

/// Something that is read from Zalo when it is first looked at.
#[derive(Debug, Default)]
pub enum Fetched<T> {
    #[default]
    Missing,
    /// What was known before stays on screen.
    Reading(Option<T>),
    Known(T),
    Failed(String, Option<T>),
}

impl<T> Fetched<T> {
    pub fn known(&self) -> Option<&T> {
        match self {
            Self::Missing => None,
            Self::Known(known) => Some(known),
            Self::Reading(known) | Self::Failed(_, known) => known.as_ref(),
        }
    }

    pub fn known_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Missing => None,
            Self::Known(known) => Some(known),
            Self::Reading(known) | Self::Failed(_, known) => known.as_mut(),
        }
    }

    pub fn is_reading(&self) -> bool {
        matches!(self, Self::Reading(_))
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(error, _) => Some(error),
            _ => None,
        }
    }

    fn take(&mut self) -> Option<T> {
        match std::mem::take(self) {
            Self::Missing => None,
            Self::Known(known) => Some(known),
            Self::Reading(known) | Self::Failed(_, known) => known,
        }
    }

    pub fn start(&mut self) {
        *self = Self::Reading(self.take());
    }

    pub fn answered(&mut self, result: Result<T, String>) {
        *self = match result {
            Ok(known) => Self::Known(known),
            Err(error) => Self::Failed(error, self.take()),
        };
    }
}
