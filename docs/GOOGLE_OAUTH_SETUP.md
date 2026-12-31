# Connect Google Calendar

A read-only subscription needs the calendar's ICS address. To send edits back
to Google, connect an account and enable **Send edits to Google** for that calendar.
The app uses one Google account per local calendar database.

## Prepare a desktop client

Skip these steps if you already have a Google desktop client with Calendar
access.

1. Select or create a project in [Google Cloud](https://console.cloud.google.com/)
   and enable the **Google Calendar API** under **APIs & Services → Library**.
2. In **Google Auth Platform**, complete **Branding** and **Audience**. For a
   personal account, choose **External**. If the project is in testing, add
   your Google account as a test user. See [Google's consent setup](https://developers.google.com/workspace/guides/configure-oauth-consent).
3. Under **Clients**, create a client with application type **Desktop app**.
   Keep its client ID and any issued client secret somewhere private. See
   [Google's desktop setup](https://developers.google.com/workspace/calendar/api/quickstart/python#authorize_credentials_for_a_desktop_application).
   Keep downloaded client files outside the repository.

Rust Calendar asks for `openid` and `email` to identify the account. It requests
`https://www.googleapis.com/auth/calendar.events` to read and change events on
calendars the account can access. This permission can cover more calendars than
the ones you configure here. See [Google's Calendar permissions](https://developers.google.com/workspace/calendar/api/auth).

## Sign in and check the connection

1. Unlock your desktop credential store. Open **Settings** with **Ctrl+S** and
   scroll to **Google account**. Choose **Set up Google sign-in** or, if
   an account is already linked, **Manage Google account**.
2. Enter the **Desktop client ID** ending in `.apps.googleusercontent.com`.
   Enter the matching **Client secret** if Google supplied one. Never enter
   your Google password, access token or refresh token in Rust Calendar.
3. Select **Connect** or **Reconnect**. Keep Settings open and finish sign-in in
   your default browser on the same computer within five minutes. Choose the
   account with access to the target calendar and review the permissions.
4. Return to Rust Calendar and check the email shown under **Google account**.
   Use **Cancel sign-in** to abandon an attempt. Closing Settings also cancels
   a pending browser sign-in.
5. Under **Calendar Sync**, choose the calendar you want to edit.
   - Choose **Add Google calendar** for a new subscription. Enter a
     **Calendar name** and **Private link (ICS)**. Tick **Send edits to
     Google** and select **Add calendar**.
   - For a saved calendar, expand its row and choose **Edit calendar**.
     Leave **Private link (ICS)** blank to keep the saved link. Tick
     **Send edits to Google** and select **Update**. To resume a paused
     calendar, also tick **Sync this calendar** before updating.
6. On an enabled source, use **Preview Sync** to check incoming changes
   without sending edits. **Sync Now** can send queued edits to Google.
   Enabled sources also sync automatically, even if you skip the preview.

The browser returns to a temporary address on `127.0.0.1` with a random port.
Rust Calendar checks the request against this sign-in attempt and uses PKCE
with SHA-256 when exchanging the code. There is no device code to copy or
inbound network port to open. See [Google's desktop OAuth flow](https://developers.google.com/identity/protocols/oauth2/native-app).

## Where credentials go

The desktop store holds the Google access and refresh tokens, the client secret
and private ICS addresses. Rust Calendar uses Secret Service on Linux
(such as GNOME Keyring on Mint), Keychain on macOS and Credential Manager on
Windows. The database keeps the client ID, email, expiry, public feed addresses
and references to protected items. Events and account metadata remain readable
in the database and backups. Keep these files private.

On upgrade the app verifies each new store entry before clearing the old value
from the live database. If the store is locked, existing secrets can remain in
that database until migration succeeds. Local events stay available. Unlock the
store and restart Rust Calendar. New credentials cannot be saved while the
store is unavailable.

## Recover a connection

| Symptom | What to do |
| --- | --- |
| The browser does not open or sign-in times out | Check the default browser, allow local loopback connections and select **Connect** or **Reconnect** again. |
| Google refuses access | Check the desktop client ID and secret, test user, Calendar API and event permissions. |
| The access token has expired | The app normally refreshes it automatically. Open **Manage Google account** and choose **Refresh Token** to check it manually. Reconnect if Google has revoked access or the saved credential is missing. |
| A restored source is missing its private link | Unlock the credential store and [restore the original link](GOOGLE_CALENDAR_STAGE2_OPERATIONS.md#restore-a-missing-private-link) on the existing source. Check the calendar identity before allowing queued edits to resume. |

New backups exclude saved tokens, the client secret and private subscription
addresses, including the first backup before migration. Restoring a backup at
the original path can reuse credentials still present in the same desktop
store. Moving the database, reconnecting, replacing an address or restoring
a pre-migration backup can require fresh sign-in or re-entry of a link.

**Disconnect** removes the local Google credential. To withdraw access at
Google, manage the app in [Google Account connections](https://myaccount.google.com/connections).
Private subscriptions work independently of Google sign-in.

Older backups can contain working credentials. Keep them private. If a copy
was exposed, revoke Google access and reset any exposed secret calendar
address before reconnecting. See [Google's secret address guidance](https://support.google.com/calendar/answer/37648)
and [OAuth credential guidance](https://developers.google.com/identity/protocols/oauth2/resources/best-practices).

For sync history, retries and conflicts, see the [operations guide](GOOGLE_CALENDAR_STAGE2_OPERATIONS.md).
