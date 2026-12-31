# Connect a Microsoft 365 work calendar

Add the primary calendar for each Microsoft work account alongside local
events and the existing Google connection. Each Outlook account starts
paused and read-only. Editing is a separate choice for each account.

The pilot has been tested with simulated Microsoft responses. Live
sign-in, calendar comparison and write behaviour still need validation.

## Before connecting

Check that your organisation permits a local copy of appointment details
and calendar backups on this device. Use a single-tenant
[Microsoft Entra desktop registration](https://learn.microsoft.com/en-us/entra/identity-platform/scenario-desktop-app-configuration)
with **Public client/native** and the redirect URI `http://localhost`.
Rust Calendar uses the system browser, a temporary loopback port and PKCE.
It needs the directory and application IDs. It has no client secret field.

The app requests `openid`, `profile`, `offline_access` and delegated
[Calendars.ReadWrite](https://learn.microsoft.com/en-us/graph/permissions-reference#calendarsreadwrite).
This grant permits editing. Rust Calendar limits access to the primary
calendar and leaves editing off until you enable it. If Microsoft requires
approval, ask your administrator for delegated consent for the intended
user. The app needs no application permissions, mail access or shared
calendar access.

## Preview before saving appointments

1. In **Settings**, expand **Add Microsoft 365 account** below the Google
   account controls. Enter the **Directory (tenant) ID** and
   **Application (client) ID** from the app registration.
2. Choose **Sign in with Microsoft** and select the work account in your
   browser. Check the displayed address under **Configured Sources**.
3. Choose **Preview next 7 days**. The preview counts changes without
   saving events or sending edits. It may refresh your sign-in.
4. Set the name, poll interval and date range. The defaults are 15 minutes,
   30 days back and 90 days ahead. Select **Enabled** and **Update**. This
   makes the source eligible for automatic sync immediately.
5. Choose **Sync Now** and compare times, recurring meetings and all-day
   dates with Outlook. Leave editing off while validating the connection.

## Edit standalone appointments

Only enable editing when you intend to send changes to this account.
Check the pending list first. Automatic sync can send queued changes
as soon as editing is enabled.

1. Under the correct Outlook address, choose **Allow Outlook edits…**.
   Read the confirmation and choose **Enable Outlook editing**.
2. Choose **Sync Now**. Rust Calendar checks ownership and the current
   version before making existing appointments editable.
3. In **New Event**, choose the work account under **Calendar**. The default
   is **Local calendar**. Save a title, location and date or time range.
   Timed and all-day appointments are supported.
4. To change an appointment, open it, check the Outlook address and select
   **Save** after editing. To remove it, select **Delete** and confirm the
   displayed account. The appointment and linked countdowns remain until
   Outlook confirms the deletion.

Use Outlook for meetings, invitations, online meetings, recurring series,
individual occurrences and private appointments. Rust Calendar also keeps
entries read-only when it cannot verify ownership or version. Descriptions,
categories, custom colours and recurrence are unavailable for Outlook edits.

## Review pending changes

A saved edit appears locally and is locked until the next successful sync.
**Sync Now** sends edits. **Preview Sync** never sends them. An interrupted
create keeps its transaction ID across restarts. Updates and deletions check
the remote appointment again before sending.

If a change needs review, inspect it in Outlook and in **Settings** under
the correct account. **Discard change…** removes an unsent local creation
and its linked countdowns, restores the earlier local values for an update,
or withdraws a pending deletion. It cannot undo a request that Microsoft
has already accepted. Select **Sync Now** afterwards to check the result.

## Pause, disconnect or recover

- **Turn off Outlook editing** keeps queued changes on this device and
  stops sending them. Downloads can continue.
- Clear **Enabled** and choose **Update** to pause all sync for the account.
  Resuming a writable account can send the remaining queue.
- Choose **Disconnect…** and confirm to remove the saved credential.
  Cached appointments, pending changes, countdowns and backups remain.
  Disconnecting leaves the Entra grant in place.
- **Reconnect Outlook** requires the same account and primary calendar.
  Reconnection turns editing off. Restoring a backup also pauses calendars
  that had Outlook editing enabled, so old edits cannot replay on startup.
- A partial download leaves the last complete view intact. A missing event
  must be in the checked range and remain missing through a grace period
  before removal. Shortening the date range does not clear the cache.

## Work data on this computer

Rust Calendar stores the subject, time, location and identifiers needed to
match appointments. Entries with restricted or unknown sensitivity display
as **Private appointment** without a location. The app does not request
message bodies or attachments. With editing enabled, it checks whether
the attendee list is empty, then discards the list.

Local backups include cached events, pending changes and account details.
The refresh token stays in the desktop credential store. Calendar exports
ask for confirmation when a work account is present, even if paused.
Cancelling the prompt stops the entire export.
