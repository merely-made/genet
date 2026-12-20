use std::marker::PhantomData;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct PropertyBindingKey<T> {
    pub id: u64,
    #[serde(skip)]
    marker: PhantomData<T>,
}

impl<T> PropertyBindingKey<T> {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            marker: PhantomData,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum PropertyValue<T> {
    Value(T),
    Binding(PropertyBindingKey<T>, T),
}
