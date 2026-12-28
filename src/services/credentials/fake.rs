//! Unit tests cannot contact the developer's real credential store.
use anyhow::{ensure, Result};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
use zeroize::Zeroizing;

thread_local! {
    static ITEMS: RefCell<HashMap<String,String>> = RefCell::default();
    pub(crate) static LOCKED: Cell<bool> = const { Cell::new(false) };
}

pub fn read(key: &str) -> Result<Option<Zeroizing<String>>> {
    ensure!(!LOCKED.get(), "Test credential store locked");
    Ok(ITEMS.with_borrow(|map| map.get(key).cloned().map(Zeroizing::new)))
}

pub fn write(key: &str, value: &str) -> Result<()> {
    ensure!(!LOCKED.get(), "Test credential store locked");
    ITEMS.with_borrow_mut(|map| map.insert(key.into(), value.into()));
    Ok(())
}

pub fn delete(key: &str) -> Result<()> {
    ensure!(!LOCKED.get(), "Test credential store locked");
    ITEMS.with_borrow_mut(|map| map.remove(key));
    Ok(())
}
