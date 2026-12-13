//! Interactive states and values that depend on them. Flutter's
//! `WidgetState`, `Set<WidgetState>` and `WidgetStateProperty`.

use std::fmt;
use std::rc::Rc;

/// One interactive state of a component. Flutter's `WidgetState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetState {
    /// The pointer is over the component.
    Hovered,
    /// The component has keyboard focus.
    Focused,
    /// The component is being pressed.
    Pressed,
    /// The component is being dragged.
    Dragged,
    /// The component is selected (checked, on, current).
    Selected,
    /// Content scrolls under the component.
    ScrolledUnder,
    /// The component cannot be interacted with.
    Disabled,
    /// The component has an error.
    Error,
}

impl WidgetState {
    const fn bit(self) -> u8 {
        match self {
            Self::Hovered => 1,
            Self::Focused => 1 << 1,
            Self::Pressed => 1 << 2,
            Self::Dragged => 1 << 3,
            Self::Selected => 1 << 4,
            Self::ScrolledUnder => 1 << 5,
            Self::Disabled => 1 << 6,
            Self::Error => 1 << 7,
        }
    }
}

/// A set of [`WidgetState`]s, as a bit set.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct WidgetStates(u8);

impl WidgetStates {
    /// No states.
    pub const NONE: Self = Self(0);

    /// The set holding `states`.
    pub fn of(states: impl IntoIterator<Item = WidgetState>) -> Self {
        states.into_iter().fold(Self::NONE, Self::with)
    }

    /// Whether `state` is in the set.
    pub const fn contains(self, state: WidgetState) -> bool {
        self.0 & state.bit() != 0
    }

    /// The set with `state` added.
    #[must_use]
    pub const fn with(self, state: WidgetState) -> Self {
        Self(self.0 | state.bit())
    }

    /// The set without `state`.
    #[must_use]
    pub const fn without(self, state: WidgetState) -> Self {
        Self(self.0 & !state.bit())
    }

    /// The set with `state` added when `on`, removed otherwise.
    #[must_use]
    pub const fn set(self, state: WidgetState, on: bool) -> Self {
        if on { self.with(state) } else { self.without(state) }
    }

    /// Whether the set is empty.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Shorthand for `contains(Disabled)`.
    pub const fn is_disabled(self) -> bool {
        self.contains(WidgetState::Disabled)
    }

    /// Shorthand for `contains(Pressed)`.
    pub const fn is_pressed(self) -> bool {
        self.contains(WidgetState::Pressed)
    }

    /// Shorthand for `contains(Hovered)`.
    pub const fn is_hovered(self) -> bool {
        self.contains(WidgetState::Hovered)
    }

    /// Shorthand for `contains(Focused)`.
    pub const fn is_focused(self) -> bool {
        self.contains(WidgetState::Focused)
    }

    /// Shorthand for `contains(Selected)`.
    pub const fn is_selected(self) -> bool {
        self.contains(WidgetState::Selected)
    }
}

impl fmt::Debug for WidgetStates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use WidgetState as S;
        let all = [
            S::Hovered,
            S::Focused,
            S::Pressed,
            S::Dragged,
            S::Selected,
            S::ScrolledUnder,
            S::Disabled,
            S::Error,
        ];
        f.debug_set()
            .entries(all.into_iter().filter(|s| self.contains(*s)))
            .finish()
    }
}

/// A value that depends on a [`WidgetStates`] set. Flutter's
/// `WidgetStateProperty<T>`.
///
/// Cheap to clone (the resolver is shared). Two properties are equal when
/// they share the resolver, or are both constants with equal values.
pub struct WidgetStateProperty<T> {
    inner: Inner<T>,
}

enum Inner<T> {
    All(T),
    Resolver(Rc<dyn Fn(WidgetStates) -> T>),
}

impl<T: Clone> Clone for WidgetStateProperty<T> {
    fn clone(&self) -> Self {
        Self {
            inner: match &self.inner {
                Inner::All(v) => Inner::All(v.clone()),
                Inner::Resolver(f) => Inner::Resolver(Rc::clone(f)),
            },
        }
    }
}

impl<T: PartialEq> PartialEq for WidgetStateProperty<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.inner, &other.inner) {
            (Inner::All(a), Inner::All(b)) => a == b,
            (Inner::Resolver(a), Inner::Resolver(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for WidgetStateProperty<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.inner {
            Inner::All(v) => f.debug_tuple("WidgetStateProperty::all").field(v).finish(),
            Inner::Resolver(_) => f.write_str("WidgetStateProperty::resolve_with(..)"),
        }
    }
}

impl<T: Clone + 'static> WidgetStateProperty<T> {
    /// The same value in every state. Flutter's `WidgetStatePropertyAll`.
    pub fn all(value: T) -> Self {
        Self {
            inner: Inner::All(value),
        }
    }

    /// A value computed from the states. Flutter's
    /// `WidgetStateProperty.resolveWith`.
    pub fn resolve_with(f: impl Fn(WidgetStates) -> T + 'static) -> Self {
        Self {
            inner: Inner::Resolver(Rc::new(f)),
        }
    }

    /// The value for `states`.
    pub fn resolve(&self, states: WidgetStates) -> T {
        match &self.inner {
            Inner::All(v) => v.clone(),
            Inner::Resolver(f) => f(states),
        }
    }
}

impl<T: Clone + 'static> From<T> for WidgetStateProperty<T> {
    fn from(value: T) -> Self {
        Self::all(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_operations() {
        let s = WidgetStates::NONE.with(WidgetState::Hovered).with(WidgetState::Pressed);
        assert!(s.is_hovered() && s.is_pressed() && !s.is_focused());
        assert!(!s.without(WidgetState::Hovered).is_hovered());
        assert_eq!(
            WidgetStates::of([WidgetState::Hovered, WidgetState::Pressed]),
            s
        );
        assert!(WidgetStates::NONE.is_empty());
    }

    #[test]
    fn property_resolves() {
        let p = WidgetStateProperty::resolve_with(|s| if s.is_disabled() { 1 } else { 2 });
        assert_eq!(p.resolve(WidgetStates::NONE.with(WidgetState::Disabled)), 1);
        assert_eq!(p.resolve(WidgetStates::NONE), 2);
        assert_eq!(WidgetStateProperty::all(5).resolve(WidgetStates::NONE), 5);
        assert_eq!(p.clone(), p);
    }
}
