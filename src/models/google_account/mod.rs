//! Only non-secret status is returned to the settings UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoogleAccount {
    pub oauth_client_id: Option<String>,
    pub account_email: Option<String>,
    pub expires_at: Option<String>,
    pub has_credential: bool,
    pub legacy_pending: bool,
}

impl GoogleAccount {
    pub fn is_connected(&self) -> bool {
        self.has_credential
            && self
                .account_email
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
    }
}
