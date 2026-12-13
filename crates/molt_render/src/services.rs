//! Services: a typed map on the [`RenderTree`](crate::RenderTree) for things
//! render objects need that do not belong to one node, such as the font
//! collection.
//!
//! This replaces the global singletons and shared handles Flutter uses. Each
//! type has at most one value, keyed by its [`TypeId`].
//!
//! During an intrinsic size or dry layout pass the map is moved out of the
//! tree into the pass, so objects can reach a service mutably while the tree
//! itself is only borrowed shared. It is put back when the pass ends.

use std::any::{Any, TypeId};
use std::collections::HashMap;

/// The typed service map. One value per type.
#[derive(Debug, Default)]
pub(crate) struct Services {
    map: HashMap<TypeId, Box<dyn Any>>,
}

impl Services {
    /// Stores `value`, returning the previous value of the same type.
    pub(crate) fn insert<T: Any>(&mut self, value: T) -> Option<T> {
        self.map
            .insert(TypeId::of::<T>(), Box::new(value))
            .and_then(|old| old.downcast::<T>().ok())
            .map(|old| *old)
    }

    /// The value of type `T`, if any.
    pub(crate) fn get<T: Any>(&self) -> Option<&T> {
        self.map.get(&TypeId::of::<T>())?.downcast_ref::<T>()
    }

    /// The value of type `T`, mutably, if any.
    pub(crate) fn get_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.map.get_mut(&TypeId::of::<T>())?.downcast_mut::<T>()
    }

    /// Takes the value of type `T` out of the map.
    pub(crate) fn remove<T: Any>(&mut self) -> Option<T> {
        self.map
            .remove(&TypeId::of::<T>())
            .and_then(|old| old.downcast::<T>().ok())
            .map(|old| *old)
    }

    /// How many services are stored.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}
