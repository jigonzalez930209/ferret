# What users value

A study made on 29 December 2026 to decide what goes into Ferret `v0.43.0` – `v0.50.0` and the official
plugins `v0.14.0` – `v0.20.0`. The plan that comes out of it is in the [roadmap](/project/roadmap).

## Where it comes from

- **Votes (👍) on the public trackers** of Files, Arke, RustyFiles, COSMIC Files, GNOME Files, Nemo, Thunar, Yazi,
  Double Commander, Explorer++, Marta, QuickLook and PowerToys, read that day.
- **Two long discussions on Hacker News**: [File Pilot](https://news.ycombinator.com/item?id=43091466) and
  [a native file manager for the Mac](https://news.ycombinator.com/item?id=48814952).
- **Ferret's own data**: its four issues, and the downloads of each package and plugin.
- **Ferret's code**, to tell what is really missing.

What it does not tell: those who vote are mostly advanced users, and votes add up over years, so an old project
has more. KDE does not give the votes of Dolphin in its public data. Nobody was interviewed. The downloads of
Ferret are few and include our own checks, so they give an order and not a size.

## What is asked for, and what Ferret has

| What people ask for | Votes | Ferret 0.42 |
|---|---|---|
| Linux version of a modern file manager | Arke 79, RustyFiles 62 | **Has it** |
| macOS version | Arke 44 | Preliminary since `v0.54.0`, complete in `v0.55.0` |
| Jump to a file by typing | GNOME 136 | Has it |
| Folder tree, folders that open inside the list | Files 93 + 14, COSMIC 26, Marta 14 | **Missing** |
| Search everything at once | Files 66 | Has an index; it is not kept up to date by the system |
| Column view | COSMIC 61, Files 38 | Has it |
| Fast and reliable | Files 48 | Partly: see below |
| Ferret in the Open and Save windows of other programs | Arke 46 + 15 + 7, Files 17, Nemo 11 | **Missing** |
| SFTP, FTP, WebDAV | Files 43 + 19 + 11, Yazi 56 | Has it |
| The icons that Windows gives to files | Arke 40 + 6 | **Missing** |
| Conflicts, queue and pause of copies | GNOME 17 + 16 + 11, COSMIC 19 | Pause and speed yes; **no queue**, conflicts without a picture |
| Choose which terminal opens | GNOME 22 | **Missing** |
| New file from a template | GNOME 30 | **Missing** |
| Swipe with two fingers to go back | GNOME 26 | **Missing** |
| State of Git on the files | Arke 24 + 21 | Has it (plugin) |
| Choose what the right-click menu has | PowerToys 270, Files 19 + 8 | Pinned entries only; **no menu of other programs on Windows** |
| Links: create, see and follow them | COSMIC 17 + 12, Files 17 | **Cannot create them** |
| Open or change something as administrator | COSMIC 13 + 12, GNOME 11, Marta 8 | **Missing** |
| Menu when dragging with the right button | Files 18 | **Missing** |
| Rename many files | Arke 22, COSMIC 14, Marta 8 | Has it |
| Tags | Arke 19, Marta 10 | Has it |
| Preview of Photoshop and design files | PowerToys 77 + 21 | PSD yes; **`.ai`, `.eps`, `.dds`, `.tga` no** |
| Preview of Office files | QuickLook plugin with 585 stars, the first of all | Has it |

## What it means

1. **The opening is to be the same on every system.** The most voted request of the two most followed new rivals is
   Linux, and the third of Arke is macOS. Ferret already is on Linux and Windows with one look and one set of keys.
2. **Speed and trust go before features.** It is the reason people give to leave the Explorer of Windows, and also to
   leave Files. The rivals publish times against each other; Ferret has none published. Its copier takes files one
   by one, and the rivals several at once.
3. **What fails today is the basics.** The three open issues of Ferret are about them: a folder that still looks
   empty after copying into it ([#54](https://github.com/jigonzalez930209/ferret/issues/54)), a deletion refused
   inside Google Drive ([#55](https://github.com/jigonzalez930209/ferret/issues/55)) and a trash that fails without
   saying why ([#56](https://github.com/jigonzalez930209/ferret/issues/56)). They go first.
4. **Ferret is hard to find.** It is only on GitHub: not on winget, Scoop, Flathub or the AUR. It has no ARM64
   packages, which Arke has. It speaks two languages.
5. **Being replaced by Ferret has to be complete.** People who switch meet the old one again in the Open and Save
   windows, in the right-click menu and in "show in folder".
6. **The 40 plugins are the difference.** No rival seen here previews so much without other programs. The most
   downloaded are Markdown, documents, PDF, Office, code, SVG and Git: polishing those is worth more than new ones.

## Warnings taken from the rivals

- RustyFiles is flagged by antivirus programs. One of the files named is `rustyfiles_dialog.dll`, by its name the
  one for the Open and Save windows (its code was not read). **Ferret will not inject anything into other programs.**
- A false site gives malware in the name of RustyFiles. The page and the README have to say where Ferret is
  published.
- RustyFiles also makes a dock and a weather widget, and part of its requests is about them, one of them to take
  the dock out. **Ferret stays a file manager.**
- The stars of a project a few weeks old say little about how much it is used. They are not a goal here.

## macOS: what has to be decided

| Matter | What is known |
|---|---|
| Signing | The Apple program costs 99 USD a year. An individual [cannot ask for the free one](https://developer.apple.com/support/fee-waiver) |
| Without signing | Each user has to allow the program by hand. Homebrew [announced](https://brew.sh/2025/11/12/homebrew-5.0.0) that its catalog turns off unsigned programs since September 2026; a catalog of our own would still work |
| Machines | GitHub [ends its Intel Macs in autumn 2027](https://github.com/actions/runner-images/issues/13008). Apple silicon is the main target |
| Permissions | macOS asks for each protected folder; a file manager needs **Full Disk Access**, that only the user can give |
| Replacing the Finder | No official way was found. To be tried before it is promised |
| Sandbox of the plugins | There is none for macOS yet: Linux and Windows have theirs |

## How we will know

Without telemetry: Ferret does not send anything.

- Issues about losing, locking or not showing files: **none open for more than one release**.
- Published times, with the script that measures them, against the Explorer, GNOME Files and Dolphin.
- Downloads by package, before and after being on each catalog.
- Each release is tried by at least three people who did not write it, from `v0.44.0` on.
