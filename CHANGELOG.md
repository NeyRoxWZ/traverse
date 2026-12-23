# Changelog

All notable changes to Traverse. Versions follow [semantic versioning](https://semver.org).

## 0.6.35 (experimental)
- New: use the Mac's camera on the PC (Discord, video calls). Turn on "Share my camera" on the Mac, then on the PC: icon menu > Other computers > Use its camera. Needs OBS Studio installed on the PC (not running) for its virtual camera. Off by default, and the Mac's camera is on only while the PC uses it.

## 0.6.34 (experimental)
- Changed: the live screen window shows only the screen: no title bar, frame or black bars. Controls appear when the mouse is over it (top edge on Windows).
- Fixed (Windows): the live screen, search and shelf windows could not be resized. Drag the edges; the live screen also has a maximize button.
- Fixed (Mac): "View its screen" and "Find a file" could open no window at all.
- Improved: the live screen window opens as large as the screen (Discord films a window at its real size, so the small window looked bad), with full screen on double-click or F11 on Windows.
- Improved: sharper live screen: 1600 px / 15 fps (light), 1920 px / 30 fps (normal), 2560 px / 30 fps (high), and faster display on Windows.

## 0.6.31 (experimental)
- Fixed: cursor barely moving on a controlled Mac when moves arrive in bursts over Wi-Fi, which made going back need a lot of pushing. macOS reports a stale cursor position right after a move, so grouped moves cancelled each other out.
- Changed back: the return delay follows your setting again (0.6.27 forced it to 0.08 s, which did not address the cause).
- Fixed (Windows): leftover Traverse windows or a stuck old version could keep the network port or the program file busy after an update. They are now closed, and the log says who holds the port.
- Improved: live screen uses the native macOS screen stream (full frame rate, much less CPU), sends nothing while the screen is still, and shows the real pointer on both systems.

## 0.6.30 (experimental)
- Changed: the live screen quality is now chosen right in the tray menu (computer > View screen > simple preview / light / normal / high quality). The settings row is gone.

## 0.6.29 (experimental)
- New: the mouse pointer is now drawn in the live screen.

## 0.6.28 (experimental)
- New: live screen of the other computer. In Settings, "Watch the other screen live" (off / light / normal / high quality); then "View screen" in the tray opens a smooth window you can share in Discord. Off by default: the other computer only works while the window is open.

## 0.6.27 (experimental)
- Fixed: returning from the controlled computer needed far too much pushing. The return delay now follows the quick setting on both computers, and the push is no longer missed when macOS reports the cursor position late.

## 0.6.26 (experimental)
- Fixed: going back from the controlled computer could get stuck (cursor trapped, random clicks needed). The "give the mouse back" message was sent only once; it is now repeated until it gets through.
- Fixed: going back is less sensitive to Wi-Fi hiccups.

## 0.6.25 (experimental)
- Fixed (Mac): notifications still showed the Script Editor icon (macOS refuses system notifications for self-signed apps). They're now Traverse-style bubbles with the Traverse logo, top right, like on Windows.
- Fixed (Mac): *System Settings › General › Login Items* showed a generic "exec" icon for Traverse. It now shows Traverse with its logo.

## 0.6.24 (experimental)
- Fixed (Mac): notifications showed the Script Editor icon. They now come from Traverse itself, with its icon (macOS asks once to allow them).

## 0.6.23 (experimental)
- What's new: **Set up** now goes straight to the setting itself, scrolls to it and highlights it, instead of just opening the page.
- Fixed (Mac): the switches for *Phone app* and *Shared folder* weren't aligned with the others. *Drop where I release* is also in *Settings › General*.

## 0.6.22 (experimental)
- **Phone app** (*Settings › General*, off by default): a page you add to your phone's home screen. Send photos, files and text to the computer, copy its clipboard, get the files it shared. Works with each computer on its own, no pairing needed. Same Wi-Fi.
- **Profiles** (*Settings › About* and the icon menu): save your current settings under a name, apply them in one click.
- **Drop where you release**: a file dragged to the other computer lands in the Finder/Explorer window or on the desktop under the mouse (can be turned off: then the received-files folder).
- **Find a file on the other computer** (icon menu › Other computers): search by name, then get it.
- **Print on the other computer** (icon menu › Other computers › Print a file here).
- **Shelf** (icon menu): set files aside on the edge of the screen, send them to another computer when you like. On Mac you can also drag them back out.
- **Screen alignment** (*Settings › Switching*): choose which part of the edge leads to each computer, for screens of different sizes.
- **Sound follows the headset**: plug or unplug a headset and the other computers' sound and the mic follow the system's output and input.

## 0.6.21 (experimental)
- **The right characters, whatever the keyboard.** Keys used to be sent by position, so between a PC keyboard and a Mac keyboard `- _ @ # { } [ ] |` and AltGr/Option symbols came out wrong. Each key now carries the character it types on your keyboard; the other computer types that character when its own layout puts it elsewhere. Ctrl/Cmd + letter shortcuts use the letter, not the position.
- **More shortcuts translated**: Ctrl+Tab stays Ctrl+Tab (it used to become Cmd+Tab or Win+Tab), Win+Tab ↔ Ctrl+↑, Ctrl+Win+← → ↔ Ctrl+← →, Win+L ↔ Ctrl+Cmd+Q, Win+↓ ↔ Cmd+M, Win+R → Spotlight, F5 → Cmd+R, Win+Print Screen → Cmd+Shift+3, Cmd+Shift+Z → Ctrl+Y, Ctrl+wheel → Cmd+= / -.
- **Mac trackpad gestures on the PC** (experimental): pinch to zoom, swipe sideways with several fingers to switch desktops, swipe up to see all windows.
- **QR code**: the phone window shows the time left, live.

## 0.6.20 (experimental)
- **Shortcut to switch computer** (*Settings › Switching*, off by default): a key combination of your choice. Press once to go to the other computer, again to come back.
- **Pinned clipboard**: icon menu › History › *Pin latest copy*. Pinned texts are in the *Pinned* submenu, the same on all your computers.
- **Where's my mouse?**: shake the mouse and a ring closes in on the cursor (can be turned off).
- **Everything in the icon menu**: battery of each computer, shared sound, timer and transfers in progress, right under the status line.
- **Time spent on each computer**, today and over 7 days, in *About*.
- **Unlocking wakes the other screens** (with "lock together"). Unlocking itself stays on each computer: the system requires it.

## 0.6.19 (experimental)
- Fixed (Mac): the settings window opened in the bottom-right corner, half hidden. It now opens centered, in front.

## 0.6.18 (experimental)
- **What's new page.** After an update, the settings open on what changed since your version, each with a **Set up** button that goes straight to the right setting. No setup to redo.
- **First-time setup**: one quick last step, already filled in: what you hear in your headset, the microphone, your address for `;mail`, the shared folder, experimental versions.
- Fixed (Windows): text shortcuts weren't saved unless you left the field, so `;mail` did nothing. They're saved as you type now, and the list no longer overlaps.
- Fixed (Windows): long sound device names overlapped the text in *Settings › Sound*.

## 0.6.17 (experimental)
- Fixed (Windows): dragging a browser window to the other computer didn't open the page. The address is now read directly from the browser's address bar (Windows accessibility), without simulated keys; the old way stays as a fallback. The log says what happened at each step.

## 0.6.16 (experimental)
- **Sound: only the computer you control.** In "the computer I'm controlling" mode, the apps of the computer you're on (Discord, browser…) are muted while you control another one, and come back when you return.
- **Sound: no more double sound.** When a computer's sound goes to the headset of another one, it's muted on its own speakers (can be turned off).
- **Sound: choose your devices** (*Settings › Sound*): the output where other computers' sound plays, and the microphone sent to the controlled computer.
- **Pomodoro live**: time left next to the icon in the Mac menu bar, a small floating timer on Windows (drag it, stop it, hide it), and to the second in the icon menu.
- **Pomodoro settings** (*Settings › General*): focus and break length, end sound from the system sounds or your own file, with **Listen**.
- Windows: back to the standard Explorer to choose files and folders. Pop-ups and question windows fit their text (no more empty space at the bottom).

## 0.6.15 (experimental)
- **Text shortcuts** (*Settings › Text shortcuts*): type `;mail` then space and it's replaced by your text, in any app. Default keywords: `mail`, `phone`, `addr`, `sig`, `date`, `time` (fill in your own). Prefix and "after a space / right away" are up to you. Same shortcuts on every computer.
- **Send to phone** (icon menu): files or the clipboard, shown as a QR code. Scan it with the phone's camera (same Wi-Fi): a page opens to download or copy. Nothing to install on the phone; closed after 10 minutes.
- **Shared folder**: "Traverse Shared" in your home folder is kept identical on all your computers (added, changed and deleted files). Can be turned off in *Settings › General*.
- **View another computer's screen** (icon menu › Other computers): a small window refreshed about once a second. The other computer shows a "… is viewing your screen" notice.

## 0.6.14 (experimental)
- **Windows: Traverse-style windows everywhere.** Update questions ("Install" / "Later"), pairing requests, messages, uninstall confirmation, file and folder choosers and pop-up notifications now use Traverse's own windows instead of the plain Windows ones.
- **Windows: opening a newer downloaded file updates Traverse.** Before, it only opened the settings of the old version still running.
- **Pomodoro** in the icon menu: 25 min focus / 5 min break, started on one computer, running on all.
- **Statistics** (*Settings › About*): switches, shared copies, files sent.
- **Automatic game mode** (*Settings › General*): fullscreen game or video → shared clipboard and pop-ups paused.
- **Other computers** menu: take a **screenshot** of another computer (it arrives in Downloads) or **open one of its apps** from here.

## 0.6.13 (experimental)
- **Battery of every computer.** *Settings › Devices* shows each connected computer's battery and time left (laptops).
- **Wake up a computer.** An offline computer that was connected before gets a **Wake up** button (Wake-on-LAN: works on a wired connection when the computer allows it).
- **Synced light/dark theme** (*Settings › General*, can be turned off): switch one computer to dark mode, the others follow.
- **Recent clipboard** in the menu-bar/tray icon: the last 12 things copied on any computer; click one to copy it again.
- **Shared note** in the icon menu: one note, saved and kept the same on every computer.
- **Export / import settings** (*Settings › About*).
- Fixed: a long "update Traverse on …" message made the icon menu huge; it's short now.

## 0.6.12 (experimental)
- **Shared sound.** New *Settings › Sound* page. In your headset you can hear: the computer you're controlling (default), all computers at once, or only this one. Each computer can also stop sharing its sound. About 50 ms of delay; nothing is sent when nobody listens. Mac: needs macOS 14.6 or later to share its own sound (asks for permission once).
- **Microphone on the controlled computer.** Your headset microphone is sent to the computer you control, where apps (Discord, Zoom, FaceTime…) pick it as "Traverse Micro". Mac: install the "Traverse Micro" virtual microphone from *Settings › Sound* (asks for your password once). Windows: install the free VB-Cable.
- **Return preview.** While you push from the controlled computer to come back, the edge of your main computer now bends where the cursor will reappear, like in the other direction.

## 0.6.11 (experimental)
- **Move a browser window to the other computer.** Drag a Chrome, Safari, Edge, Brave, Arc, Opera, Vivaldi or Firefox window by its title bar against the edge: it closes here and its pages open in the other computer's default browser (every tab from a Mac, the visible tab from Windows).
- **Move a document window (Mac).** Drag a Preview, Pages, Word, TextEdit… window against the edge: its file is sent and opens on the other computer.
- **Files, links and windows now also travel back** from the controlled computer to the one you're using (before, only the other way worked).
- Fixed (Windows): pushing against the edge while moving a window did nothing, not even the animation.

## 0.6.10 (experimental)
- **New Windows installer.** Opening the downloaded file now shows a proper Traverse installer: choose whether it starts with Windows and whether to add a desktop shortcut, watch the progress, then **Open Traverse**. (`--silent` still installs without a window.)
- **Nicer Mac disk image.** The .dmg opens on a clean window that shows where to drag Traverse.

## 0.6.9 (experimental)
- **Same version everywhere.** Computers running different versions of Traverse no longer work together half-way: they are kept apart and each one says which computer to update ("PC-Salon has an older version of Traverse (0.6.8): update it to 0.6.9"). Older versions (0.6.7 and before) are detected too.
- **Updates ask first.** When a new version is found, Traverse asks "Do you want to install it now?" instead of installing silently. *Settings › Updates* shows the same question with an **Install** button.
- **Clear installing screen.** While an update installs, the settings window shows "Installing, please wait…" with a spinner until Traverse has restarted, instead of "Traverse is not running".
- **Experimental versions** switch (*Settings › Updates*): get new versions before they are marked stable.

## 0.6.8 (stable)
- Changing the side of a computer applies immediately, even while it is controlling this one (no need to go back through the old side first).
- Arrival preview: while you push against the edge, the other computer shows a light distortion exactly where the cursor is about to appear.

## 0.6.7
- Fixed: when controlling another computer from Windows, the cursor could start jumping around after a while. The mouse capture is now re-installed only if Windows really dropped it, the hidden cursor is re-centred first, and absurd jumps are ignored instead of being sent.

## 0.6.5
- **Never sleep** option (Settings › General): the computer no longer sleeps and the screen no longer turns off on its own.
- Windows: Outlook attachments, files inside a ZIP and other "virtual" files can be dragged or copied to the other computer.
- Mac: Caps Lock typed from the other computer now toggles properly.
- Mac settings window never freezes while waiting for the app.

## 0.6.4
Reliability release, after a full Mac/Windows audit.
- **No more random cut-offs**: computers exchange a heartbeat during a session, a short Wi-Fi hiccup (up to 8 s) no longer ends it, the "I'm coming" message is re-sent if lost, and a session that really stops is closed cleanly on both sides (all keys and buttons released).
- Windows: mouse/keyboard capture is re-installed during control (Windows silently removes it when the app is slow), and big clipboard images are processed off the main thread.
- Mac: a button or key held before switching no longer stays stuck; lost key releases are recovered.
- Files: any file name now works across systems (`?`, `*`, `:`, `CON`… are adapted), symlinked folders are sent, received clipboard files are kept a day.
- **Send files like LocalSend**: "Send files…" in the menu-bar/tray icon, and *Send to › Traverse* in Windows Explorer. Notifications when files are sent and received.
- Links surrounded by a title are recognised when dragged.
- Placing a computer on an occupied side moves the other one instead of stacking both; forgetting a computer also tells it; replayed packets from older sessions are refused.
- The controlled computer never goes to sleep while you use it.
- Mac: Traverse copies itself into Applications when opened from the disk image; Uninstall button (Mac and Windows) in About.
- Settings: side picker directly in Switching, real logo in the Windows sidebar, Mac settings no longer overwrite the computer list, a few untranslated buttons fixed.

## 0.6.3
- Computers paired with the same code (very first versions) now appear in *My computers*, so their side can be set.
- A notification tells you when Traverse has been updated.
- Windows: title bar in the app's colors, setup assistant opens directly in its narrow window, drawn checkmarks.

## 0.6.2
- Fixed: clipboard images larger than 1 MB (most screenshots) were not transferred.
- Choose where dragged files arrive (Downloads, Desktop or any folder).
- Better detection of files dragged from Mac apps.
- Updates are checked every hour (instead of every 6 hours).

## 0.6.1
- Only one Traverse runs at a time, and it starts only once at login (duplicate startup entries are cleaned up).
- Vertical first-launch assistant on Mac and Windows.
- The settings window of a previous version is closed after an update.

## 0.6.0
- **Several computers**: up to 4, one per side of the screen. Layouts are synced between computers.
- **First-launch assistant**: language, permissions (Mac), find your other computer, where it is.
- **6 languages**: English, French, Spanish, German, Portuguese, Italian.
- **Translated shortcuts** between Windows and Mac (Alt+Tab → Cmd+Tab, Alt+F4 → Cmd+Q, Win+Shift+S → Cmd+Shift+4…), respecting the keyboard layout.

## 0.5.1
- Traverse is open source (GPL-3.0). Updates now come from this repository.

## 0.5.0
- Windows: real installation (Start menu, desktop shortcut, *Installed apps* entry, uninstall).
- One-click pause, synced between computers.
- No switching while a game or video is fullscreen.
- Drag a link across the edge to open it on the other computer.
- Computers on the network are listed: click **Connect**, accept on the other one.

## 0.4.0
- Shared clipboard for images and files, drag & drop files across computers.
- Synced lock and sleep (only when you lock, not on idle).
- Green/orange dot on the icon showing which computer you're controlling.
- Excluded apps, manual IP address. Universal Mac app (Apple Silicon + Intel) and `.dmg`.

## 0.3.5
- Shared clipboard (text). Screen distortion animation on Mac.

## 0.3.x
- First public builds: mouse & keyboard sharing, encrypted network, settings window, automatic updates.
