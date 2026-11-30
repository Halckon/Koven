//! Read-only planner facts stay inline until a scoped worker actually needs them.
use std::{ops::Deref, rc::Rc};

pub(super) enum PlannerIndex<T> {
    Owned(T),
    Shared(Rc<T>),
}

impl<T> From<T> for PlannerIndex<T> {
    fn from(value: T) -> Self {
        Self::Owned(value)
    }
}

impl<T> Deref for PlannerIndex<T> {
    type Target = T;

    fn deref(&self) -> &T {
        match self {
            Self::Owned(value) => value,
            Self::Shared(value) => value,
        }
    }
}

impl<T: Default> PlannerIndex<T> {
    pub(super) fn share(&mut self) -> Self {
        if let Self::Owned(value) = self {
            *self = Self::Shared(Rc::new(std::mem::take(value)));
        }
        let Self::Shared(shared) = self else {
            unreachable!("sharing promotes an inline index")
        };
        Self::Shared(Rc::clone(shared))
    }
}
