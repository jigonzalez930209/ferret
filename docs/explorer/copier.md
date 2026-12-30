# The copier

Every copy and move, whether from paste, drag-free **Copy to…** (<kbd>F5</kbd>) or
**Move to…** (<kbd>F6</kbd>), runs in Ferret's own copy engine on a background thread.
You can keep browsing, start more copies or close the copier window while it works.

![The copier](/screenshots/copier.png)

## What you see

- **Current file and speed**, a progress bar with the percentage and the **ETA**.
- **Average speed**, elapsed time and the files done out of the total.
- A **speed history** graph of the last two minutes.
- The **file list** with the state of each item: waiting, copying, verifying, done,
  skipped or failed.
- The **log** of problems.

## Controls

- **Pause / Resume** take effect between two chunks: a pause is immediate, even in the
  middle of a large file.
- **Cancel** stops after the current chunk and removes the partly written file.
- **Verify** (BLAKE3 or SHA-256, set in Settings › Copy Engine) re-reads every copied
  file and compares checksums. You can switch it on or off while the copy runs.

- **Try Again** copies only what failed. When another program has a file on Windows, its name is said.

## Several copies

On hard disks and USB drives, where two copies at once are slower than one after another, the
second one waits for its turn. **Start Now** does not wait, and **Next in Line** puts it before the
others. Settings › Copy Engine › **One copy after another** says when: on hard disks and USB,
always or never.

Small files are copied several at once where that helps: eight on an SSD, four on a network drive
and one on the rest. Change it in **Small files at once**.

## When it finishes

A copy that ends with every file done or skipped, and nothing failed, cancelled or
logged, closes its window by itself after a few seconds; the window counts down
("Closing in 3 s"). Pointing at the window keeps it open. Choose the delay, or
**Never**, in Settings › Copy Engine › **Close when done**. A copy with any problem
stays open so you can read the log.

## Safe by design

- Data is written to a hidden `.name.ferret-part` file and **renamed only when it is
  complete**, so a crash or cancel never leaves a half-copied file with the real name.
- A **move on the same disk is a rename**: instant, whatever the size.
- A folder cannot be copied into itself.
- Timestamps and permissions are kept.
- **Errors never stop the batch.** An unreadable file is logged and marked failed, and
  the rest is copied. The summary tells you how many items were done, skipped and
  failed.

## Conflicts

When a target already exists, the copier follows the rule in Settings › Copy Engine,
or asks, with the picture, the size and the date of both:

| Choice | Effect |
|---|---|
| Overwrite | Replace the existing file |
| Overwrite if newer | Replace it only if the source is more recent |
| Skip | Keep the existing file |
| Rename | Keep both: the copy gets a free name such as `photo (2).jpg` |

Tick **Apply to all** to use the same answer for the rest of the job.
