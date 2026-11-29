use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AramMode {
    Aram,
    Kiwi,
}

impl AramMode {
    pub fn from_queue_id(id: u64) -> Option<Self> {
        match id {
            450 => Some(Self::Aram),
            2400 => Some(Self::Kiwi),
            _ => None,
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "ARAM" => Some(Self::Aram),
            "KIWI" => Some(Self::Kiwi),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Aram => "ARAM",
            Self::Kiwi => "KIWI",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueIdentity {
    Aram(AramMode),
    Other,
    Unknown,
}

impl QueueIdentity {
    /// The client can reuse mode labels. A numbered queue names the actual mode.
    pub fn from_lcu(queue_id: Option<u64>, label: Option<&str>) -> Self {
        if let Some(id) = queue_id.filter(|&id| id > 0) {
            return AramMode::from_queue_id(id).map_or(Self::Other, Self::Aram);
        }
        match label.filter(|label| !label.is_empty()) {
            Some(label) => AramMode::from_label(label).map_or(Self::Other, Self::Aram),
            None => Self::Unknown,
        }
    }

    pub fn from_draft(
        flow_queue: Option<u64>,
        draft_queue: Option<u64>,
        label: Option<&str>,
    ) -> Option<Self> {
        let flow_queue = flow_queue.filter(|&id| id > 0);
        let draft_queue = draft_queue.filter(|&id| id > 0);
        if flow_queue.zip(draft_queue).is_some_and(|(flow, draft)| flow != draft) {
            return None;
        }
        Some(Self::from_lcu(flow_queue.or(draft_queue), label))
    }

    pub fn aram_mode(self) -> Option<AramMode> {
        match self {
            Self::Aram(mode) => Some(mode),
            Self::Other | Self::Unknown => None,
        }
    }
}
