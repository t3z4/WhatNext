# Owner capture checklist

One sitting, owner device only. These native frames unlock the
anatomy gate for surfaces that have no frozen reference pair yet.
Checked parity stands at 19/110 after the batch 148 panel and emoji lane;
these frames close variant and unpaired surface gaps, and a
capture alone never checks an item.

## Setup, once

- Phone: same device as the frozen frames, portrait, native
  resolution (921x2048 on that device), status bar included, no
  crop, no edit, send the original files. Default system font size.
  Locale may stay as is; text content is masked during the diff.
- Desktop: WhatsApp Web in a 1440x900 logical window, browser zoom
  100 percent, no sidebar or devtools, full window capture.
- Every frame: settled state, no keyboard, no dialog, no menu, no
  toast, no scroll in progress. Wait for avatars and thumbnails to
  load. Real names, photos, and numbers are fine; content regions
  are masked and frames stay out of the public repo.
- Name files exactly as listed. Suffix `-scrolled` only where the
  row says so.

## Pass 1: phone, dark theme

| file | surface and state | opens item |
|---|---|---|
| `status-list-dark-mobile.png` | Status tab at top: My status row, Recent and Viewed sections visible | 50 |
| `status-viewer-dark-mobile.png` | Viewer open on one photo status, progress segments visible, chrome shown | 51 |
| `calls-list-dark-mobile.png` | Calls tab at top: favorites row and recent calls with direction icons | 63 |
| `calls-detail-dark-mobile.png` | One call history detail page, fully loaded | 66 |
| `channels-list-dark-mobile.png` | Updates tab scrolled to Channels: followed channels with unread badges | 54 |
| `channels-directory-dark-mobile.png` | Channel directory or explore page at top | 55 |
| `channels-view-dark-mobile.png` | One followed channel open, posts visible, follow state shown | 56 |
| `search-empty-dark-mobile.png` | Global search just opened, empty query, recent or hint state | 68 |
| `search-results-dark-mobile.png` | Global search with a query that returns chats and messages, keyboard closed | 68 |
| `new-chat-dark-mobile.png` | New chat contact list at top: New group, New contact, alphabetical contacts | 70, 71 |
| `profile-editor-dark-mobile.png` | Profile editor from settings root, disc and all rows in one screen | 42 |
| `profile-editor-scrolled-dark-mobile.png` | Only if phone or username rows sit below the fold: scrolled to the last row | 42 |
| `settings-notifications-dark-mobile.png` | Settings, Notifications page at top: category rows and switches settled | 44 |
| `settings-appearance-dark-mobile.png` | Settings, Appearance page at top: chat theme, app icon, app theme rows | 44 |
| `settings-chat-theme-dark-mobile.png` | Appearance, Chat theme page at top: preview, swatches and rows settled | 44 |

Note for the profile editor: state whether the disc shows a photo
or the camera placeholder. Do not delete a photo to force the
placeholder; the disc interior is masked either way.

## Pass 2: phone, light theme

Switch the app to light theme and repeat the same surfaces, same
scroll positions, with `light` in place of `dark`:
`status-list`, `calls-list`, `channels-list`, `search-empty`,
`search-results`, `new-chat`, `profile-editor`,
`settings-notifications`, `settings-appearance`,
`settings-chat-theme` (plus `profile-editor-scrolled` only if it
was needed in pass 1).
That is 10 or 11 frames. Opens the light half of items 42, 44,
50, 54, 63, 68, and 70.

## Pass 3: desktop, dark then light

1440x900, chat list visible in every frame. Take each row in dark,
then switch theme and repeat in light. 10 frames total.

| file pattern | surface and state | opens item |
|---|---|---|
| `desktop-home-{dark,light}.png` | Chat list plus open conversation, rail visible | 6, 7, 10, 11 |
| `desktop-settings-root-{dark,light}.png` | Settings root panel open over the shell | 42 |
| `desktop-profile-editor-{dark,light}.png` | Profile editor panel, all rows visible | 42 |
| `desktop-status-{dark,light}.png` | Status panel with My status and recent rows | 50 |
| `desktop-channels-{dark,light}.png` | Channels panel with followed channels | 54 |

## After capture

Send the folder as originals. Each frame becomes a manifest pair
against the matching app capture at the same framing, scored with
the anatomy gate: anatomy at most 2.00 percent, worst band at most
4.00 percent, at least 90 percent of seats within 2 pt and none
over 4 pt, mask at most 50 percent of scope. A surface that fails
gets a fix lane; an item is checked only when every part it names
(desktop and mobile, light and dark, state, live backing) is
proven, not on one passing frame.
