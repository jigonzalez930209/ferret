# Reading the table of NTFS

Windows keeps a table (the MFT) with every file of an NTFS drive. Programs that read it list a
whole drive much faster than walking it folder by folder. This is the study of whether Ferret
should. **It should not, for now.**

## What was measured

On a Windows Server 2025 machine of the CI, with
`cargo run --release -p ferret-confine --example ntfs_table -- C`. Its drive C: had 1.27 million
files in 222,000 folders. One machine, and a virtual one: a computer of yours will give others.

| Listing the whole drive | Walking it, as Ferret does | Asking NTFS for its table |
|---|---|---|
| Nothing read yet | 511 s (450 s in another run) | 54 s |
| Again, with what Windows kept | 10.1 s | 2.2 s |
| What it gives | names, sizes, dates | names and folders, **no sizes** |

The first walk came after the table had been read once, which may have helped it. On a small
drive (13,000 files) both take a few hundredths of a second, and there is nothing to gain.

## What it would cost

- **Administrator rights.** The drive is opened as a whole. Ferret would have to ask for them, and
  a file manager that runs as administrator is a worse one: Windows does not let files be dragged
  to it from programs that do not, and everything it opens would have its rights. The way out is a
  second program with those rights that only lists, which is more to install and to trust.
- **Sizes are not in that answer.** For the sizes of the folders, that is where the walk is slow to
  wait for, the table itself has to be read and understood: 1.4 GB on that drive, in a format of
  which Ferret would have to keep its own reader.
- **Only NTFS, only Windows.** The walk is still needed for the rest.

## Decision

Not now. The gain is large the first time a very full drive is listed, and small afterwards. It
would be looked at again if people ask for the sizes of whole drives, as a separate program that
is installed only by who wants it.
