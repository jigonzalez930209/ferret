# Filter and search

The box in the toolbar does two things.

## Filter as you type

Typing narrows the current folder to the names that contain the text (case does not
matter). It is instant, even in folders with tens of thousands of entries. Clear the
box or press <kbd>Esc</kbd> to see everything again.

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
| `content:"two words"` | Files with that text inside |
| `re:^IMG_\d+` | Names that match a regular expression |

Each filter in use shows under the toolbar; click it to remove it. Results tell which
folder they are in, and their menu has **Show in Its Folder**. **Settings › Behavior ›
Search skips files ignored by Git** leaves out what `.gitignore` lists.

## Instant search

**Settings › Behavior** can keep the names of the folders you choose in a small index, so
a search there answers at once even on slow disks. You choose which folders, what to leave
out and how large it may get. It follows changes by itself and can be deleted at any time.
