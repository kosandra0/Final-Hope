# Changelog

## 1.2.0 (2026-12-21)

- New: encrypted backup. Settings > Backup saves your identity, contacts, groups and messages in Downloads, sealed with a passphrase you choose (files and pictures are not included). On a new device, choose "Restore from a backup" on the first screen. Nothing is uploaded
- New: the username field says what is wrong while you type, and counts the characters
- New: console command `diagnostics export` shows the whole report, then lets you copy it
- Checks run on GitHub for every change
- New: a new logo, as the app icon on Windows and Android and at the top of the website
- New: themes in Settings: Signal, Aqua, Glitch, Error and Hacker
- New: Settings > Updates checks GitHub for a newer version, can check by itself once a day and tell you, and installs it after checking its checksum
- New: on Android, the app keeps running after it is swiped away, with a setting for notifications and battery limits
- New: on Windows, "Start with Windows" and "Keep running in the tray when the window is closed"
- New: search also finds nearby people who aren't contacts yet, with an Add button; group screens can search contacts
- New: "Share code" sends your contact code to another app
- New: a player for voice notes that matches the theme, and copy buttons for the links in About
- Fixed: the "Looking for GPS" panel no longer covers the chat

## 1.1.0 (2026-12-21)

**Update both devices.** In 1.0.0, phones could be found over Bluetooth but never searched, so two phones never met.

- Fixed: phones now search over Bluetooth too, so that two phones can find each other
- Fixed: the app brings up Android's question to turn on Bluetooth, and says what else is missing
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
- Background use on Android, if turned on

Known limits are listed in the README.
