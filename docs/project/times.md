# How fast it is

These times are taken with `scripts/times.sh`, that anybody can run. The ones below are of
Ferret 0.43.0 on an AMD Ryzen 9 6900HX with an NVMe disk (ext4, Linux 7.0). They are of one
computer and one day: yours will be others.

| What | Ferret |
|---|---|
| Open a folder with 1,000 files | 0.03 s |
| Open a folder with 100,000 files | 0.3 s |
| Open a folder with 1,000,000 files | 3.1 s, with 310 MB of memory in all |
| Delete 20,000 files for good | 0.3 s |

Opening is measured inside the program, without the window of the system or the graphics card.

| 20,000 small files | Time |
|---|---|
| Copied by Ferret, and kept by the disk | 1.0 s |
| Copied by Ferret, verified one by one | 1.1 s |
| `cp -r`, and told to the disk (`sync`) | 1.3 s |
| `cp -r`, that does not wait for the disk | 0.6 s |
| To the trash with Ferret | 2.4 s |
| To the trash with `gio`, the tool of GNOME | 4.8 s |

Ferret waits until the disk says that it has the files before it says that a copy is done. Up to
0.42 it waited for each file: the same copy took 89 s.

**Not measured yet:** the Explorer of Windows, and the windows of GNOME Files and Dolphin.
