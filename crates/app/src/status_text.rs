//! Text for the vault state line.

use s3_commander_core::app_state::VaultStatus;

#[allow(dead_code)] // the phase 3 placeholder used it; kept for the status line of a later screen
pub fn vault_status_text(status: VaultStatus) -> &'static str {
    match (status.exists, status.unlocked) {
        (false, _) => "No vault yet",
        (true, false) => "Vault exists (locked)",
        (true, true) => "Vault unlocked",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_each_vault_state() {
        assert_eq!(vault_status_text(VaultStatus { exists: false, unlocked: false }), "No vault yet");
        assert_eq!(vault_status_text(VaultStatus { exists: true, unlocked: false }), "Vault exists (locked)");
        assert_eq!(vault_status_text(VaultStatus { exists: true, unlocked: true }), "Vault unlocked");
    }
}
