use gpui_kit::{Axis, EntityId};

use super::OpenTab;

#[derive(Clone, Copy)]
pub(super) enum SplitDirection {
    Right,
    Left,
    Top,
    Bottom,
}

pub(super) enum PaneLayout {
    Pane {
        id: usize,
        active: Option<EntityId>,
    },
    Split {
        id: usize,
        axis: Axis,
        children: [Box<PaneLayout>; 2],
    },
}

impl Default for PaneLayout {
    fn default() -> Self {
        Self::Pane {
            id: 0,
            active: None,
        }
    }
}

impl PaneLayout {
    pub(super) fn select(&mut self, pane: usize, tab: EntityId) {
        match self {
            Self::Pane { id, active } if *id == pane => *active = Some(tab),
            Self::Split { children, .. } => {
                for child in children {
                    child.select(pane, tab);
                }
            }
            _ => {}
        }
    }

    pub(super) fn split(
        &mut self,
        source: usize,
        target: usize,
        tab: EntityId,
        remaining: Option<EntityId>,
        direction: SplitDirection,
    ) {
        match self {
            Self::Pane { id, active } if *id == source => {
                if *active == Some(tab) {
                    *active = remaining;
                }
                let original = Box::new(std::mem::take(self));
                let new = Box::new(Self::Pane {
                    id: target,
                    active: Some(tab),
                });
                *self = Self::Split {
                    id: target,
                    axis: match direction {
                        SplitDirection::Left | SplitDirection::Right => Axis::Horizontal,
                        SplitDirection::Top | SplitDirection::Bottom => Axis::Vertical,
                    },
                    children: match direction {
                        SplitDirection::Left | SplitDirection::Top => [new, original],
                        SplitDirection::Right | SplitDirection::Bottom => [original, new],
                    },
                };
            }
            Self::Split { children, .. } => {
                for child in children {
                    child.split(source, target, tab, remaining, direction);
                }
            }
            _ => {}
        }
    }

    pub(super) fn retain(self, tabs: &[OpenTab]) -> Option<Self> {
        match self {
            Self::Pane { id, active } => {
                let first = tabs.iter().find(|tab| tab.pane == id)?;
                Some(Self::Pane {
                    id,
                    active: active
                        .filter(|active| {
                            tabs.iter().any(|tab| tab.pane == id && tab.id() == *active)
                        })
                        .or(Some(first.id())),
                })
            }
            Self::Split {
                id,
                axis,
                children: [first, second],
            } => match (first.retain(tabs), second.retain(tabs)) {
                (Some(first), Some(second)) => Some(Self::Split {
                    id,
                    axis,
                    children: [Box::new(first), Box::new(second)],
                }),
                (remaining, None) | (None, remaining) => remaining,
            },
        }
    }
}
