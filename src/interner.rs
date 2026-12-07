//! String interning for constants and identifiers.

use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug, Default)]
pub struct Interner {
    map: HashMap<String, Rc<str>>,
}

impl Interner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, text: &str) -> Rc<str> {
        if let Some(existing) = self.map.get(text) {
            return existing.clone();
        }
        let rc: Rc<str> = Rc::from(text);
        self.map.insert(text.to_string(), rc.clone());
        rc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interns_to_the_same_allocation() {
        let mut interner = Interner::new();
        let a = interner.intern("hello");
        let b = interner.intern("hello");
        assert!(Rc::ptr_eq(&a, &b));
        let c = interner.intern("world");
        assert!(!Rc::ptr_eq(&a, &c));
    }
}
