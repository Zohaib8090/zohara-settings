# KDE Wallet

Apps such as Claude and Brave keep their sign-in in KDE Wallet. With the wallet off, or locked, they can ask for a
new sign-in after every restart. The owner's decision of 2026-12-05: the wallet is **on** by default (this replaces
the 2026-10-08 "off by default").

| Situation | What happens |
|---|---|
| Installed system, sign-in with a password | PAM (`pam_kwallet5`) hands the password to the wallet service, which unlocks the wallet, or creates it if there is none |
| Live USB session | `zohara-settings --wallet-default` switches the wallet off |
| Automatic sign-in | The wallet cannot unlock by itself; Privacy & security says so |
| Password changed in Settings > Accounts (your own) | Choice: change the wallet password too (default), or keep it |
| Password changed for another person | Settings says that their wallet keeps its old password |
| Wallet still locked after a password sign-in | `zohara-settings --wallet-check` shows a notification: **Fix** or **Don't remind me** |
| Wallet password forgotten | Privacy & security > **Reset…** moves the wallet into `~/.local/share/kwalletd/backup-<date>/`; nothing is deleted |

Systems on which the old default already switched the wallet off are **not** changed: the person turns it on with the
switch.

## Limits

- KDE gives programs no way to hand a wallet a new password. Changing it always uses KDE's own window, and Settings
  cannot tell whether the new password typed there equals the sign-in password. The sign-in check catches a mismatch.
- Lock state is read from the secret service (`org.freedesktop.secrets`, collection `kdewallet`, property `Locked`).
  `org.kde.KWallet.isOpen` is not used: it only knows wallets opened through that interface, not by PAM.

## Files

`src/backend/wallet.rs` (state, change, reset, sign-in check), `src/pages/privacy.rs` (rows and dialogs),
`src/pages/accounts.rs` (the choice in the password window), `data/zohara-wallet-*.desktop` (autostart).
