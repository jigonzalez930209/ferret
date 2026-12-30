# Filter and search

The box in the toolbar does two things.

## Filter as you type

Typing narrows the current folder to the names that contain the text (case does not
matter). It is instant, even in folders with tens of thousands of entries. Clear the
box or press <kbd>Esc</kbd> to see everything again.

The button beside the filter has a menu with kinds, dates, sizes, the extensions of the folder and
your labels: it writes the filter for you, and can keep it as a collection.

## Search subfolders

Press <kbd>Enter</kbd> in the box to search **every subfolder** of the current one.
Results stream in as they are found, and the window stays responsive the whole time.
The search:

- matches names (see below for contents);
- skips hidden files and folders unless hidden files are shown (<kbd>Ctrl</kbd>+<kbd>H</kbd>);
- does not follow symbolic links, so it cannot loop;
- stops after 5,000 matches;
- is cancelled as soon as you navigate away or start another search.

<kbd>Ctrl</kbd>+<kbd>F</kbd> puts the cursor in the box from anywhere.

## Inside files and other filters

| Write | Finds |
|---|---|
| `content:"two words"` | Files with that text inside, also those that a plugin can read |
| `re:^IMG_\d+` | Names that match a regular expression |
| `duration:>10m` | Sounds and videos longer than that (also `90s`, `1h30m`, `<1:30`) |
| `width:>=1920`, `height:<600` | Pictures and videos by their size in pixels |
| `dimensions:>=1920x1080` | The same, both at once |

`duration:` and the size of videos need FFmpeg (`ffprobe`) installed.

Each filter in use shows under the toolbar; click it to remove it. Results tell which
folder they are in and, with `content:`, the line where the text is. Their menu has **Show in Its Folder**. **Settings › Behavior ›
Search skips files ignored by Git** leaves out what `.gitignore` lists.

## Instant search

**Settings › Behavior** can keep the names of the folders you choose in a small index, so
a search there answers at once even on slow disks. You choose which folders, what to leave
out and how large it may get. It follows changes by itself and can be deleted at any time.

Mark **Also what is inside the files** and Ferret also reads, little by little, the texts,
pictures and videos of those folders. After that, `content:` opens only the files that may have
the text, and the filters of duration and size answer at once. The texts are not kept, only marks
of what they have, in a file that only you can read. Files that have changed are read again.

**Up to date at every moment** has the system tell Ferret what changes, so that a new file is found in about a second.
On Linux there is a limit of folders that can be watched; past it, each search looks at the disk, which is slower.

## Rules with plugins

A rule in **File › Automation Rules** can give each new file to a plugin. When the plugin proposes
another name or place, nothing is done: it waits in **To review**, where you accept or discard it.
**Do what it proposes without asking me** does it at once, only inside the folder of the rule. Both
can be undone with <kbd>Ctrl</kbd>+<kbd>Z</kbd>.
