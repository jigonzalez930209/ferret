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

- matches names, not file contents;
- skips hidden files and folders unless hidden files are shown (<kbd>Ctrl</kbd>+<kbd>H</kbd>);
- does not follow symbolic links, so it cannot loop;
- stops after 5,000 matches;
- is cancelled as soon as you navigate away or start another search.

<kbd>Ctrl</kbd>+<kbd>F</kbd> puts the cursor in the box from anywhere.
