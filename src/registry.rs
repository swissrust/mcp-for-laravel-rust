use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

/// What a handler answers with, once it is done.
pub(crate) type Answer<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// Decides, each time agents ask, whether something is offered.
pub(crate) type Condition = Arc<dyn Fn() -> bool + Send + Sync>;

/// What packages and the application registered under a name, for the whole process.
pub(crate) struct Registry<T>(RwLock<BTreeMap<String, T>>);

impl<T: Clone> Registry<T> {
    pub(crate) const fn new() -> Self {
        Self(RwLock::new(BTreeMap::new()))
    }

    pub(crate) fn insert(&self, name: &str, entry: T) {
        self.0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(name.to_owned(), entry);
    }

    pub(crate) fn all(&self) -> Vec<T> {
        self.0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .cloned()
            .collect()
    }
}

/// Whether a name is one the protocol's clients accept: letters, digits, `_`, `-`, and `.`,
/// and 128 characters at most.
pub(crate) fn is_plain(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

/// Whether a name is taken as it is, and says so in the log when it isn't.
pub(crate) fn accepts(kind: &str, name: &str) -> bool {
    let plain = is_plain(name);
    if !plain {
        tracing::error!(
            target: "mcp",
            name,
            "The {kind} wasn't registered: a name holds letters, digits, `_`, `-`, and `.`, and 128 characters at most."
        );
    }
    plain
}
