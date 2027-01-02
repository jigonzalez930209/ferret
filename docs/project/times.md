# How fast it is

These times are taken with `scripts/times.sh`, that anybody can run. The ones below are of
Ferret 0.53.0, before its release, on an AMD Ryzen 9 6900HX with an NVMe disk (ext4, Linux 7.0). They are of one
computer and one day: yours will be others.

| What | Ferret |
|---|---|
| Open a folder with 1,000 files | under 0.1 s |
| Open a folder with 100,000 files | 0.34 s |
| Open a folder with 1,000,000 files | 3.4 s, with 310 MB of memory in all |
| Delete 20,000 files for good | 0.33 s |

Opening is measured inside the program, without the window of the system or the graphics card.

| 20,000 small files | Time |
|---|---|
| Copied by Ferret, and kept by the disk | 1.0 s |
| Copied by Ferret, verified one by one | 1.1 s |
| `cp -r`, and told to the disk (`sync`) | 1.2 s |
| `cp -r`, that does not wait for the disk | 0.8 s |
| To the trash with Ferret | 3.0 s |
| To the trash with `gio`, the tool of GNOME | 5.5 s |

Ferret waits until the disk says that it has the files before it says that a copy is done. Up to
0.42 it waited for each file: the same copy took 89 s.

**Against 0.43.0.** Both were taken on the same day, one after the other, three times each: none
of these times is worse. The figures published for 0.43.0 were lower for `cp` and `gio` too, which
are not ours: compare only times taken on the same day.

**Not measured yet:** the Explorer of Windows, and the windows of GNOME Files and Dolphin.
