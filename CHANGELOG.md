# Changelog

What changed in each release of FluxCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/FluxCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.FluxCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.33 (2027-01-02)

**Improved:** With the phone on its side and the keyboard open, a long title takes one line instead of two, and the field you type in stays in sight in a few more cases.

**Under the hood:** the libraries for the connection to the keyring are up to date. When a server sends FluxCtrl on to another address, that address is no longer told where it came from.

## v1.0.32 (2027-01-01)

**Joining a community.** The cursor is in the field for the link when the window opens, and Enter goes on.

**Long messages with large text.** With the text twice as large, or in a narrow window, a long message at the bottom keeps its first and last line. In German, French and Dutch, long words in messages are split where they should be.

Seen on a PC with the phone's system: the window for joining, with a made-up server; the longest messages in German and French on a screen of 360 points, in normal and double text; 7 pages in German and French on that screen, also with larger text; 400 starts, half of them on one processor core and half of them with the app lock on. On a Fairphone 6: the update from the version before with a PIN, a wrong and the right PIN, and five locked starts. Not seen on the phone itself: joining a community.

## v1.0.31 (2027-01-01)

**"Remove friend" asks first.** One tap used to end the friendship at once. Now FluxCtrl asks whether you mean it.

**Starting a thread.** The cursor is in the field for the name when the page opens.

**Numbers as you write them.** In German, French and Dutch the size of a file has a comma: 3,8 MB.

**Settings saved for the first time are always kept.** Rarely, a file that was read at the very moment it was first saved counted as unreadable until the next start. That was found in a test, never seen in the app.

Seen on a PC with the phone's system: a friend kept and a friend removed, a thread started, with a made-up server; 7 pages in German and French on a screen of 360 points, also with larger text; starting with the app lock's file cut short, missing and damaged: FluxCtrl stayed locked; 400 starts, half of them on one processor core and half of them with the app lock on. On a Fairphone 6: the update from the version before with a PIN, a wrong and the right PIN, and five locked starts. Not seen on the phone itself: removing a friend.

## v1.0.30 (2026-12-31)

**A custom status keeps its end.** When you opened a custom status that ends by itself and saved it again, for example to correct a word, it stayed for ever: the end was reset to "Don't clear" without a word. Now the time it ends, for example "18:41", is the first choice and stays chosen until you pick another one. If you changed a status in an earlier version and it should have ended, look at it once.

**An emptied note is really no note.** When you clear your note about somebody, FluxCtrl now tells the server that there is none, instead of sending an empty one.

Seen on a PC with the phone's system and a made-up server: a status with an end changed and saved, then set to "Don't clear" and to "Today", and a note emptied, each time with what the server got. Every page in German and French on a screen of 360 points; at rest at most 10 ms of processor time in 30 seconds; 400 starts, half of them on one processor core and half of them with the app lock on. On a Fairphone 6: the update from 1.0.29 with a PIN, a wrong and the right PIN, five starts, and a status with an end changed and opened again. Not tried: a real Fluxer account with this version.

## v1.0.29 (2026-12-31)

**Fixed:** **Screen readers no longer end the app.** When a page with a link in a message or a profile was closed while a screen reader was on, FluxCtrl could end by itself a moment later: GTK entered such a link twice, and the second entry pointed nowhere once the page was gone. It's entered once now. Nothing changes when no screen reader is used.

Seen on a PC with the phone's system and a made-up server, with a test program that reads the pages the way a screen reader does: 1.0.28 ended at the third page, this version went through 87 pages. Also with the reading started while a page was already open, and stopped and started again. There too: 400 starts with and without a PIN, and the pages at 360 pixels wide in German and French. On a Fairphone 6: scrolling a long chat full of links is as smooth as before, and the update from 1.0.28 with a PIN. Not tried: a real screen reader on the phone, a real server, and a reader whose very first question to the app is what's under the finger, on a link; that may still go wrong.

## v1.0.28 (2026-12-31)

**Fixed:** **GIFs no longer stop the app.** On the Fairphone 6 a GIF of some sizes, for example 640 x 352, made the whole app stand still as soon as it started over: the phone's video chip gets stuck there. FluxCtrl now plays GIFs with the processor. That takes more of the processor than with the chip while one plays (for a 1280 x 720 film about one core instead of a quarter), and calls still use the chip. The word "GIF" on a picture is white on dark now and can be read on every picture. A page that was open while the phone was on its side fits the screen again afterwards in large text. After a window to save a file, the app could now and then close by itself; that is fixed. Tested on a Fairphone 6 with a made-up server: GIFs of 640 x 352 and 1280 x 720 playing round after round, a jump in one, and the update from 1.0.27 with a PIN. On a PC with the phone's system: 400 starts with and without a PIN, settings saved to a file and restored, the pages at 360 pixels wide in German and French. Not tried: a call and a real server.

## v1.0.27 (2026-12-30)

**Fixed: "Forgot PIN?" asks the keyring first.** When the phone's keyring stayed shut, what FluxCtrl keeps on the phone could already be erased although the app lock stayed on. Now nothing is erased until the keyring is open.

Checked on a PC with the phone's system and made-up data: "Forgot PIN?" with the phone's question refused, the keyring's question closed, not answered, and answered after 25 seconds, and with the PIN typed in the meantime; the pages on a screen of 360 points, in German and French, also with large text. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.26 (2026-12-30)

**Fixed:** with very large text a menu could be wider than the screen, so that part of its lines was missing. Long lines now wrap.

**Fixed:** a big photo you attach no longer holds up the page while its small picture is made.

**Fixed:** signing out at the very moment a sign-in is being saved now waits for it, so nothing of it is left behind.

**Better:** the page to make an account asks for a "Password" and says below it that it needs at least 8 characters; the words in empty text fields are shown whole at large text.

Checked on a PC with the phone's system and made-up data: the pages in German and French with large text and long names; the app lock turned on and off with both keyring services; 400 starts one after another, half of them with the app lock on and half on one processor core. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.25 (2026-12-30)

**Fixed:** while the phone's keyring is still being asked for your sign-in, FluxCtrl no longer shows the page to sign in for a moment.

**Fixed:** a PIN typed while the phone asks for the keyring's password now says "Waiting for the keyring", and FluxCtrl opens by itself after the answer.

**Fixed:** turning the app lock off could lose a sign-in that was renewed at that very moment: FluxCtrl then had to be signed in again. It is now kept.

Checked on a PC with the phone's system and made-up data: the keyring's password asked and answered late, also with a PIN typed in the meantime; the app lock turned off while the sign-in was written again and again; the pages in German with large text and long names; 400 starts one after another, half of them with the app lock on and half on one processor core. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.24 (2026-12-30)

**Better:** On the app lock's page a wrong PIN is now always told in sight, also with the phone on its side and the page scrolled down. During the wait after five wrong tries the page stays where you scrolled it, so "Forgot PIN?" can be reached. When "Forgot PIN?" isn't confirmed, the page says that nothing was deleted.

When the server can't be reached from the start, Chats, Communities and Inbox say so and have a "Try again" button. Before, there was no button, and the Inbox stayed empty. While something loads, a turning circle shows; it was there before too, but the phone's system no longer drew it, so the page looked empty.

At large text the note "Offline" beside the app's name no longer makes the page wider than the screen, long titles and descriptions go on in a second line, long words in the settings get smaller letters instead of breaking, and the sign-up page repeats its two long field names below the fields. In German your device is called "Telefon" everywhere.

JPEG XL pictures are no longer opened, also not as a sender's picture in a notification: a damaged one could keep the system's picture reader busy for ever.

Tested on a Fairphone 6: updating over 1.0.23 with an app PIN, unlocking by touch and with typed digits. The rest was seen in the same system on a PC, with a made-up server. Turning the phone itself and a finger on the screen were not tried.

## v1.0.23 (2026-12-30)

**Fixed:** a poll, a preview or a name with a very long word or link no longer makes a chat wider than the screen, so the send button stays in reach.

**Changed:** "Forgot PIN?" on the lock screen asks for your phone's password before it signs you out and deletes anything. A wrong password, or closing the question, deletes nothing.

**Fixed:** when the server can't be reached from the start, Chats and Communities say so instead of staying empty. With a keyboard, Enter on the PIN page always gives the PIN. With large text, titles and headings go over two lines.

Checked on a PC with the phone's system: a chat with a poll, a preview, a link of 300 letters and a long file name, at normal and large text, upright, on its side and at the height that the keyboard leaves; "Forgot PIN?" with a wrong and a closed question, with a fingerprint during the question, and with two taps at once (nothing was deleted each time), and confirmed (the sign-in was gone); 200 starts one after another, half of them with the app lock on. On a Fairphone 6: updated over 1.0.22 with an app PIN, the same chat with messages sent, a server that was away and came back, and "Forgot PIN?" refused and confirmed with a stand-in for the phone's question. Not tried: a real Fluxer server, the phone's own password question with a real password, and a real finger on the screen.

## v1.0.22 (2026-12-29)

Hidden text (spoilers) in a link preview and in "About me" can now be shown with a tap, and people, channels and web links in "About me" open. In the picture viewer, making a picture smaller also works when the second finger comes later, and a swipe from the left edge closes it.

## v1.0.21 (2026-12-29)

a message the server refuses now stays in the chat with the reason, and holding it offers "Try again" and "Delete"; before, it went back into the text field and could get mixed up with what you were typing. When the server doesn't answer, the app says it isn't known whether the message was sent. Tapping hidden text could end the app; that no longer happens. Holding your finger on a mention or a link opens the message's menu instead of the link, and you can scroll the chat when your finger starts on a message with a link. The chat no longer jumps after you add a reaction.

## v1.0.20 (2026-12-29)

Chats keep less in memory: the rows of a chat that was drawn anew stayed in memory, which added up with every message you sent (in a test on a PC, 12 messages took 37 MB, now 2). Long menus: with the phone on its side the last lines of the menu of a message, such as Delete, could not be reached; now the menu scrolls. A long new post scrolls along while you type. In a low window (on its side, with the keyboard open) the tab bar steps aside, and the field you type in comes back into sight when you turn the phone. Tested on a PC with the phone's system and a stand-in for the server, at normal and double text size; a long post, sending, the menu of a message, and the update from 1.0.19 with an app PIN, a change of the PIN and a restart were also checked on a Fairphone 6.

## v1.0.19 (2026-12-28)

With the phone on its side and the keyboard open, the message field stays on the screen: suggestions, the top bar and in the end the messages make room, and come back afterwards. The newest message stays in view when the keyboard opens, unless you were reading higher up. In large text, long button texts take two lines instead of being cut off. When the keyring doesn't say whether a new PIN was saved, the app now tells you so and asks for it again. The keys for notifications are read from the keyring with more care. A rare case in which the app wouldn't have opened is gone; it was found by reading the code and never seen in FluxCtrl. Tested on a PC with the phone's system, with a stand-in server: writing at every window height, upright and sideways, in normal and large text. On a Fairphone 6: writing and sending in a chat, and the update from 1.0.18 with an app PIN, a change of the PIN and a restart. Writing sideways with the phone's own keyboard was not tried, a real Fluxer server neither; the message about an unclear PIN was not seen, as that case can't be made happen on purpose.

## v1.0.18 (2026-12-28)

A page no longer jumps up when it is drawn again while you are further down. "Mark unread" now shows in the list right away, and is taken back with a message when the server refuses it. A status the server refuses is put back on the page and for others. A video that can't be saved for playing says so.

## v1.0.17 (2026-12-27)

The app lock could go off again behind its own page when the phone locked right after you had set it up; it now stays on. A long press on a chat, and its menu, are no longer lost when a message arrives at that moment; slow taps aren't either. If you unlock with your finger, the app asks for your PIN once after this update; after that only the fingers enrolled at that moment open it, and a finger added later asks for the PIN first. If the app locks while you change your PIN or turn the lock off, that ends and nothing is changed behind it; when you leave Settings during the question for your finger, the reader is given back. At large text the inbox, the emoji page, profiles, titles and buttons fit the screen. Messages you missed while the connection was gone are fetched when it comes back. Loading that failed can be tried again, and an answer that comes late no longer replaces what you asked for since. Notification settings and profile buttons show what is really set, also when the server refuses a change, and messages appear on top of an open sheet instead of behind it. Of several pictures the one you tapped opens, and zooming in keeps the spot you tapped. The custom status opens with the cursor in the text. A picture that can't be shown says so; one with too many pixels could take all of the phone's memory. Tried on a PC with the phone's system, with made-up accounts and a stand-in server and fingerprint reader, in English, Dutch, German and French; on a Fairphone 6 with the same stand-ins: the update from 1.0.16 with the PIN and then the finger, setting up the lock while the phone locks, long presses and menus while messages arrive, messages missed while the server was gone, loading and searching again after a failure, a setting the server refused, the third of several pictures with zoom, a picture that can't be shown, the custom status, and large text in German; a real finger and real servers were not tried.

## v1.0.16 (2026-12-26)

**Fixed:** Tapping a notification for the chat that is already open no longer takes you to the list of chats; "Reply" puts the cursor in that chat, and what you had typed stays. What you were writing stays when you leave a chat, for each channel apart. A message or an edit that couldn't be sent comes back with its files and the message it answers. Drafts are kept in memory only, so they go when you close FluxCtrl. Links, notifications and other apps only open a page, or put text ready for you to send; nothing is sent or changed without a tap in FluxCtrl. Turning on "Unlock with fingerprint" asks for your PIN first. When the app locks, or you leave the PIN page, while the lock is being turned off, the lock stays on. A setting that can't be saved is said, and a "Colour from wallpaper" that couldn't be saved no longer leaves the new colours. Checked on a Fairphone 6 with a made-up account on a stand-in server on the phone itself; not tried with Fluxer's own server, with a real finger, or with real calls.

## v1.0.15 (2026-12-25)

New: short vibrations on tabs, switches and PIN keys, and a firmer one for a wrong PIN and for holding a chat, community, channel, thread or message, in the same places as on Android. They follow the phone's own feedback setting. Tried on the phone: tabs, switches, the PIN and holding a chat; the others go by the code. Fingerprint not tried.

## v1.0.14 (2026-12-25)

**Fixed:** incoming calls didn't ring: the phone's service for ringtones and vibration refused the request, so there was only the notification. Now it's asked the right way, and the ringing ends when the caller hangs up and after a minute at most.
**Fixed:** when the same person hung up and called again within a minute, the second call stopped ringing too early. When somebody else calls while it rings, the first notification goes away.
**Fixed:** a damaged account, settings or app lock file is no longer treated as empty. It's kept next to the new one, and FluxCtrl tells you once. When it isn't clear whether the app lock is on, FluxCtrl waits for the phone's keyring instead of opening.
**Fixed:** a change that the server sends on to another address is no longer counted as done; FluxCtrl says so.
**Changed:** the keys on the PIN page stay in place when a message above them gets longer.
Seen on a Fairphone 6 with a stand-in for the ringing service: ringing, the caller hanging up, and the end after a minute. Not tried: the real ringtone, answering, declining, two callers at once, and a server that sends changes on.

## v1.0.13 (2026-12-25)

**Fixed:** the app lock now covers everything of FluxCtrl, open dialogs included. After unlocking, the open chat and a half-typed message are still there.
Fixed: Settings now shows the rows of the app lock right after you turn it on or off, and the switch stays right when you cancel choosing a PIN.
Fixed: opening a menu no longer counts as leaving the app, so it doesn't lock FluxCtrl.
Fixed: the empty message field is as high as one line again.

## v1.0.12 (2026-12-24)

chats and channels open at the newest message. With large text the last message could stay cut off until something changed on the page.
Fixed: second lines in lists and the messages in the Inbox are no longer bold.
Fixed: mentions of people and channels are readable in light mode.
Fixed: the dot for unread messages sits on the tab's icon.

## v1.0.11 (2026-12-24)

with the app lock on, the right PIN opens FluxCtrl again. In 1.0.10 the lock screen could come back and stay on "Checking…".
Fixed: when this phone's keyring is slow or doesn't answer, FluxCtrl waits for it and goes on by itself, instead of asking you to sign in again.
Fixed: a PIN that couldn't be checked no longer counts as a wrong one, and the app says so.
Fixed: turning the app lock off only happens when your sign-in can be read without it.
Fixed: the wait after wrong PINs goes on while the app is closed, and doesn't start again.

## v1.0.10 (2026-12-24)

**New:** the wait in slow-mode channels counts down; mark files as a spoiler; suggestions for @everyone and @here; tags on forum posts; compact messages; load pictures always, not on mobile data or only when tapped; a custom status can end by itself; a question before age-restricted channels; who's in the call above the chat; swipe through pictures and open them in the browser; mute for 3 hours; activity and join date on profiles.

## v1.0.9 (2026-12-23)

A channel's topic shows as plain text under its name. The app lock's settings now say correctly that your phone checks the fingerprint.

## v1.0.8 (2026-12-23)

Forgot PIN: FluxCtrl now deletes your sign-in and what it keeps on the phone before it turns the app lock off, also when it is stopped halfway. Fixed: the names under Communities didn't line up.

## v1.0.7 (2026-12-22)

The inbox shows the time of today's messages once instead of twice, and the initials on an avatar without a picture skip brackets and other punctuation. If the call window can't open, the message says why in plain words.

## v1.0.6 (2026-12-22)

With the app lock on, your sign-in is now stored encrypted with the lock, so nothing can read it before FluxCtrl was unlocked (push notifications through ntfy keep arriving; the live connection starts once you have unlocked FluxCtrl after a restart). Pictures of link previews are only loaded through your instance, never from the linked site, and tapping the open tab goes back to the top.

## v1.0.5 (2026-12-18)

The app lock is harder to get around: the PIN is also tied to a secret in the phone's keyring, the lock stays on when its settings file is removed, the app locks when the phone's screen locks. PINs of 10 to 12 digits fit on the lock screen. Messages appear above the tab bar.

## v1.0.4 (2026-12-16)

Final review on a real phone: layout and text fixes (labels no longer cut off, in all four languages), lower idle CPU use where found, and screenshots for GNOME Software. Details in the commits.

## v1.0.3 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.2 (2026-12-15)

Fixes from a security review and testing on a real phone: the app lock checks one PIN at a time (also for Enter on a keyboard), plus app-specific fixes listed in the commits.

## v1.0.1 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.0 (2026-12-14)

First release.
