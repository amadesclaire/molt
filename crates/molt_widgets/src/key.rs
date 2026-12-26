//! Keys: how the framework tells widgets of the same type apart when it
//! matches a new widget list against the existing elements.
//!
//! - [`ValueKey`] wraps any `Eq + Hash + Debug` value. Two value keys are
//!   equal when they hold the same type and equal values.
//! - [`UniqueKey`] is only equal to itself (and its copies).
//! - [`GlobalKey`] is unique across the whole element tree. An element with a
//!   global key can be found through the
//!   [`BuildOwner`](crate::BuildOwner), and it is moved, not rebuilt, when
//!   its widget moves to another parent within one build.

use std::any::{Any, TypeId};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Hands out process-unique ids for [`UniqueKey`] and [`GlobalKey`].
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A key compared by value, like Flutter's `ValueKey<T>`.
///
/// Converts into a [`Key`] with `.into()`. Keys holding different types are
/// never equal, even if the values look alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ValueKey<T>(pub T);

/// A key that is equal only to itself, like Flutter's `UniqueKey`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UniqueKey(u64);

impl UniqueKey {
    /// Creates a key different from every other key in the process.
    pub fn new() -> Self {
        Self(next_id())
    }
}

impl Default for UniqueKey {
    fn default() -> Self {
        Self::new()
    }
}

/// A key unique across the element tree, like Flutter's `GlobalKey`.
///
/// Look the element up with
/// [`BuildOwner::element_for`](crate::BuildOwner::element_for) and its render
/// object with
/// [`BuildOwner::render_object_for`](crate::BuildOwner::render_object_for).
/// When a widget carrying a global key leaves one parent and appears under
/// another in the same build, the element subtree, with its state and render
/// objects, moves along instead of being rebuilt.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlobalKey(u64);

impl GlobalKey {
    /// Creates a new global key, different from every other key.
    pub fn new() -> Self {
        Self(next_id())
    }
}

impl Default for GlobalKey {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for GlobalKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GlobalKey(#{})", self.0)
    }
}

/// Object-safe view of a `ValueKey` payload.
trait ErasedValue: 'static {
    fn as_any(&self) -> &dyn Any;
    fn eq_dyn(&self, other: &dyn ErasedValue) -> bool;
    fn hash_dyn(&self, state: &mut dyn Hasher);
    fn fmt_dyn(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result;
}

impl<T: Eq + Hash + fmt::Debug + 'static> ErasedValue for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn eq_dyn(&self, other: &dyn ErasedValue) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }

    fn hash_dyn(&self, mut state: &mut dyn Hasher) {
        TypeId::of::<T>().hash(&mut state);
        self.hash(&mut state);
    }

    fn fmt_dyn(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone)]
enum Repr {
    Value(Rc<dyn ErasedValue>),
    Unique(UniqueKey),
    Global(GlobalKey),
}

/// The key carried by a [`Widget`](crate::Widget).
///
/// Build one from a [`ValueKey`], [`UniqueKey`] or [`GlobalKey`] with
/// `.into()`, or with [`Key::value`]. Cheap to clone.
#[derive(Clone)]
pub struct Key(Repr);

impl Key {
    /// A value key holding `value`. Same as `ValueKey(value).into()`.
    pub fn value<T: Eq + Hash + fmt::Debug + 'static>(value: T) -> Self {
        Self(Repr::Value(Rc::new(value)))
    }

    /// The global key, if this is one.
    pub fn as_global(&self) -> Option<GlobalKey> {
        match &self.0 {
            Repr::Global(key) => Some(*key),
            _ => None,
        }
    }

    /// The value of a value key, if this is a value key holding a `T`.
    pub fn as_value<T: 'static>(&self) -> Option<&T> {
        match &self.0 {
            Repr::Value(value) => value.as_any().downcast_ref::<T>(),
            _ => None,
        }
    }
}

impl<T: Eq + Hash + fmt::Debug + 'static> From<ValueKey<T>> for Key {
    fn from(key: ValueKey<T>) -> Self {
        Self::value(key.0)
    }
}

impl From<UniqueKey> for Key {
    fn from(key: UniqueKey) -> Self {
        Self(Repr::Unique(key))
    }
}

impl From<GlobalKey> for Key {
    fn from(key: GlobalKey) -> Self {
        Self(Repr::Global(key))
    }
}

impl From<&GlobalKey> for Key {
    fn from(key: &GlobalKey) -> Self {
        Self(Repr::Global(*key))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Repr::Value(a), Repr::Value(b)) => a.eq_dyn(&**b),
            (Repr::Unique(a), Repr::Unique(b)) => a == b,
            (Repr::Global(a), Repr::Global(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match &self.0 {
            Repr::Value(value) => {
                0u8.hash(state);
                value.hash_dyn(state);
            }
            Repr::Unique(key) => {
                1u8.hash(state);
                key.hash(state);
            }
            Repr::Global(key) => {
                2u8.hash(state);
                key.hash(state);
            }
        }
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Value(value) => {
                f.write_str("ValueKey(")?;
                value.fmt_dyn(f)?;
                f.write_str(")")
            }
            Repr::Unique(key) => write!(f, "UniqueKey(#{})", key.0),
            Repr::Global(key) => fmt::Debug::fmt(key, f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn value_keys_compare_by_type_and_value() {
        assert_eq!(Key::value(1_i32), Key::from(ValueKey(1_i32)));
        assert_ne!(Key::value(1_i32), Key::value(2_i32));
        assert_ne!(Key::value(1_i32), Key::value(1_i64));
        assert_eq!(Key::value("a"), Key::value("a"));
        assert_eq!(Key::value(7_u8).as_value::<u8>(), Some(&7));
        assert_eq!(Key::value(7_u8).as_value::<i8>(), None);
    }

    #[test]
    fn unique_and_global_keys_are_distinct() {
        let u = UniqueKey::new();
        assert_eq!(Key::from(u), Key::from(u));
        assert_ne!(Key::from(u), Key::from(UniqueKey::new()));
        let g = GlobalKey::new();
        assert_eq!(Key::from(g), Key::from(&g));
        assert_eq!(Key::from(g).as_global(), Some(g));
        assert_ne!(Key::from(g), Key::from(GlobalKey::new()));
        assert_eq!(Key::value(1).as_global(), None);
    }

    #[test]
    fn keys_hash_consistently() {
        let mut set = HashSet::new();
        set.insert(Key::value(1));
        set.insert(Key::value(1));
        set.insert(Key::value(1_u64));
        set.insert(Key::value("x"));
        assert_eq!(set.len(), 3);
        assert!(set.contains(&Key::value("x")));
    }

    #[test]
    fn debug_output_names_the_kind() {
        assert_eq!(format!("{:?}", Key::value(3)), "ValueKey(3)");
        assert!(format!("{:?}", Key::from(GlobalKey::new())).starts_with("GlobalKey(#"));
        assert!(format!("{:?}", Key::from(UniqueKey::new())).starts_with("UniqueKey(#"));
    }
}
