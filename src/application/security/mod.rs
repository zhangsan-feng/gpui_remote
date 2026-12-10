mod core;
mod external;

#[derive(Clone, Default)]
pub(crate) struct SecurityApplication;

impl SecurityApplication {
    pub(crate) fn new() -> Self {
        Self
    }
}
