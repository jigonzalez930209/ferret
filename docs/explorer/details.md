# Details and permissions

Select an item and press <kbd>Alt</kbd>+<kbd>Enter</kbd> (or **Details** in its menu or
the previewer).

![Details dialog](/screenshots/details.png)

- **General**: name, full path, MIME type, and for symbolic links their target.
- **Size**: for folders, a **live recursive count** of bytes, files and subfolders that
  updates as it walks. Hard links count once. It stops when you close the dialog.
- **Dates**: created, modified and accessed.
- **Owner**: user and group ids (Linux and macOS).
- **Permissions**: read, write and execute for owner, group and others, as checkboxes
  and as an octal number. Changing them applies `chmod` immediately. On Windows the
  only permission is **Read only**.
- **Checksums**: compute **SHA-256** or **BLAKE3** on demand, with progress, for files
  of any size. Copy the result with one click, or paste the one of the page you downloaded
  the file from to know whether it arrived whole. Faster still: copy the checksum on that
  page (or the whole `SHA256SUMS` list) and press **Compare with the copied one**.

## Many files at once

With several items selected, **Permissions and Dates…** changes permissions, owner (Linux
and macOS) and dates for all of them, and for what is inside folders if you ask for it.
