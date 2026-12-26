# Default apps > Calendar (2026-12-26)

Owner's request: a Calendar entry under default apps. Zohara Calendar is **never installed by itself**; Settings asks and the
person decides.

Code: `src/pages/default_apps/calendar.rs` (the section), `src/backend/calendar_app.rs` (what can be installed, 6 tests).

* **Calendar** lists the installed apps made for calendar files (`text/calendar`, `.ics`). Text editors are left out: an `.ics`
  file is also plain text, so GIO would offer them too.
* **Zohara Calendar** shows while the app is not here:

| This computer | What the row says |
|---|---|
| its update channel has `zohara-calendar` | **Install**, then a question, then the administrator prompt |
| the channel does not have it | "Not available yet", no button |
| no Zohara package list yet (fresh install) | **Check for updates**, which opens Zohara Update |

* Only `zohara-*` repositories count, so a package of the same name from somebody else is never installed.
* After installing it becomes the default for `.ics` files, unless another calendar app already is.
* The package lists on the computer are read; nothing is downloaded to find out. A newly published calendar appears after the
  next system update.
* `webcal:` links are not offered: Zohara Calendar does not declare them.

What the calendar's package must have for this: the name `zohara-calendar` and the launcher `os.zohara.Calendar.desktop` with
`MimeType=text/calendar;`.
