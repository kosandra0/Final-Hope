# Changelog

Lines marked [Windows] or [Android] are only about that app; the others are about both.

## 1.8.0 (2026-12-29)

- [Android] New: share your live location for 15 minutes, 1 hour or 8 hours. Your position goes to that contact every minute while FINAL-HOPE runs, until the time is up or you press Stop
- New: a live location shows as one card in the chat with the newest position and the time it is shared until, and it says when it has ended. Only the first one notifies
- New: on the Emergency screen the new-version window steps aside to a bar at the bottom, so an alert can always be sent first. Install stays on the bar
- Security: installing an update now asks GitHub again in the app itself and runs only a newer FINAL-HOPE release file whose size and SHA-256 match

## 1.7.0 (2026-12-29)

- New: see who is online. A dot on a contact's picture while their device is connected to yours, moving in the look's own way (a breathing glow, a wobbling bubble, a glitch flicker, a blinking cursor…). It stands still with reduced motion
- New: hidden text. Write ||like this|| and the words show as cipher noise until the other person taps or clicks them. Previews, search results and notifications never show them
- Fixed: the "What's new" log on each device lists only that app's changes; Windows-only fixes no longer show on phones
- New: when a newer version is out, a window shows what is in it and asks you to install it. It stays until you install the new version from it

## 1.6.0 (2026-12-28)

- New: event motions in the app's look: a short "signal" opening when the app starts, a pulse beside a message while it is sent, a breaking motion when it couldn't be delivered, an opening lock when you verify a contact, and a warning in the chat title when the connection to them drops. They stand still with reduced motion.

## 1.5.1 (2026-12-28)

- New: the first time you record a voice note, FINAL-HOPE asks for the microphone in its own window, in the look's colours
- [Windows] Fixed: the browser's microphone bubble with a web address no longer appears
- [Windows] New: on a computer the paper clip opens the file window straight away; places have their own button next to it. Phones keep the Gallery, File and Place menu
- [Windows] New: the Windows window has round corners
- [Windows] Fixed: right-clicking in the Windows app no longer shows a browser menu (Back, Refresh, Print), and browser keys such as Ctrl+R and Ctrl+P do nothing
- Fixed: "Someone else you know uses this name too" goes away once you have verified that contact

## 1.5.0 (2026-12-28)

- New: tap a person's name or picture at the top of a chat to see their username, short code, when you first met, their last seen, and how many messages, files and voice notes you have sent each other
- New: tap a group's name to see its members and how many there are; tap a member who is your contact to see their info
- New: Settings > Last seen. If you hide yours, contacts see "Hidden", and you don't see theirs either
- New: sending works like other messengers. A paper clip next to the message box opens Gallery, File and Place. The microphone turns into Send while you type: hold it to record and let go to send, slide up to lock the recording, slide left to throw it away
- New: voice notes and pictures up to 5 MB from people you added arrive without tapping Accept (Settings > Downloads can turn this off). Other files still ask first
- New: the lock screen takes the look's colours and moving background, with a glitching title and an "Access denied" glitch for a wrong PIN
- Faster files: a download now starts as soon as the offer arrives, and more of a file is on its way at once. Over the internet, a 3.7 MB picture arrived in about 2.5 seconds in our test

## 1.4.0 (2026-12-21)

- New: animated profile pictures. Settings > Profile picture: choose one of 10 looping pictures (Root Phantom, Dead Signal, Oni Protocol, Neon Veil, Poltergeist, Cipher Eye, Void Walker, Hex Wolf, Red Shift, Spectre). It plays on your Dashboard and in your contacts' chats with you; they see a change the next time their device connects to yours. Only the picture's number is sent
- New: "What's new", the icon at the top right of every screen, lists every version's changes. A dot shows until you have read it
- New: three looks with their own moving scenes: Vault (turning cipher rings), Intercept (packets rushing past) and Firewall (a hexagon shield)
- [Windows] New: on Windows, the app has its own title bar with small close, minimise and maximise buttons, and the menu can collapse to its icons (the bar at its foot). The menu takes the colours of the look
- [Android] Faster on phones: scrolling and tapping no longer stutter. On a Redmi 9A, scrolling Settings went from 10 to 14 frames per second to 38 to 52, and the Signal look's dashboard from 22 to 45. No effect was removed: the looping ones rest while you scroll
- Fixed: a touch that becomes a scroll no longer starts a wave in the cipher background

## 1.3.1 (2026-12-21)

- New: find someone far away by their exact username (Dashboard > Add someone far away), if they turned on Settings > "Let people find me by my username". It is off by default. A username isn't proof: the app says so and points to the safety numbers
- [Android] Fixed: on Android, the Install button under Settings > Updates did nothing in 1.2.0 and 1.3.0 (and showed a wrong message about the database). Install 1.3.1 once from the website; later updates install from the app

## 1.3.0 (2026-12-21)

- New: answer a message: swipe it sideways, or choose Reply. The answer shows the message it answers; tap that to jump to it
- New: "Seen 14:05:32" under your messages once the other person has opened them, with a setting to stop telling contacts when you've seen theirs
- New: Settings > Notifications: show only "New message", who sent it, or who sent it and what it says. A locked phone still shows only "New message"
- [Windows] New: Windows shows a real notification for new messages while the window is hidden or in the background
- New: Settings > App lock: a 4- or 6-digit PIN, asked when the app opens and after 30 seconds out of sight. After 5 wrong PINs, the next try has to wait. A forgotten PIN can't be reset
- New: each theme has its own fonts, shapes and motion, and a moving background (Astra scenes). The dashboard radar is a real sweep that shows only the people who are really connected
- New: a new message glitches for a second when it arrives or is sent, and scrolling adds a light glitch. "Reduce motion" turns all motion off
- New: the file chooser matches the app
- Fixed: on narrow windows, connection names no longer run under their buttons

## 1.2.0 (2026-12-21)

- New: encrypted backup. Settings > Backup saves your identity, contacts, groups and messages in Downloads, sealed with a passphrase you choose (files and pictures are not included). On a new device, choose "Restore from a backup" on the first screen. Nothing is uploaded
- New: the username field says what is wrong while you type, and counts the characters
- New: console command `diagnostics export` shows the whole report, then lets you copy it
- Checks run on GitHub for every change
- New: a new logo, as the app icon on Windows and Android and at the top of the website
- New: themes in Settings: Signal, Aqua, Glitch, Error and Hacker
- New: Settings > Updates checks GitHub for a newer version, can check by itself once a day and tell you, and installs it after checking its checksum
- [Android] New: on Android, the app keeps running after it is swiped away, with a setting for notifications and battery limits
- [Windows] New: on Windows, "Start with Windows" and "Keep running in the tray when the window is closed"
- New: search also finds nearby people who aren't contacts yet, with an Add button; group screens can search contacts
- New: "Share code" sends your contact code to another app
- New: a player for voice notes that matches the theme, and copy buttons for the links in About
- Fixed: the "Looking for GPS" panel no longer covers the chat

## 1.1.0 (2026-12-21)

**Update both devices.** In 1.0.0, phones could be found over Bluetooth but never searched, so two phones never met.

- [Android] Fixed: phones now search over Bluetooth too, so that two phones can find each other
- [Android] Fixed: the app brings up Android's question to turn on Bluetooth, and says what else is missing
- New: messages and files over the internet, through Wi-Fi or mobile data, with contact codes for people far away
- New: pictures in the chat, voice notes, a list of all files
- New: files and typing in groups
- New: search, muting, deleting single messages, and deleting old messages after a chosen time
- New: a message can be carried by several contacts in a row
- New: a short guide, an About page with the licences of the software used, and more console commands
- New look: moving cipher text, glitches and a status line. All of it stops with reduced motion

## 1.0.0 (2026-12-20)

First public version, for Windows 10 and 11 (64-bit) and Android 7 or newer (32-bit and 64-bit).

- Encrypted one-to-one messages over local Wi-Fi and Bluetooth, with delivery receipts, waiting messages and safety numbers
- Sending files: up to 100 MB over Wi-Fi and 1 MB over Bluetooth
- Typing indicator, which can be turned off
- Text groups of up to 32 people
- Emergency alerts to all contacts
- Sharing a place once
- Carrying sealed messages for contacts, if turned on
- [Android] Background use on Android, if turned on

Known limits are listed in the README.
