# If Fedora won't boot after the Neural Engine change — the way back

**When it could happen:** the first restart after the install is the first time Linux's
standard drivers touch the Neural Engine's memory units and power switches on an M2 (the
Neural Engine driver itself stays off). If the first restart hangs, use part B. The first
driver load later can freeze or restart the Mac too; that one recovers by itself on the next
boot, because the driver never loads automatically.

Everything the Neural Engine install changes on the boot side is one file on the
Fedora EFI partition, `m1n1/boot.bin` (Apple's boot loader hands over to it). Before
the change, SiliconFan's setup saved the working one as `m1n1/boot.bin.siliconfan-stock`.
Putting it back undoes the device-tree change.

## A. Fedora still boots (or boots after a second try)
Double-click **Neural Engine setup** on the Desktop and type REMOVE at the end. It restores
the stock setting, rebuilds `boot.bin` from the stock device trees and removes the
driver, firmware, hook and rules. Reboot.

## B. Fedora doesn't boot — from macOS
1. Start the Mac holding the power button until "Loading startup options" shows, pick **macOS**.
2. Open **Terminal**.
3. Find the Fedora EFI partition:
   ```sh
   diskutil list
   ```
   It's a small `EFI` partition (about 500 MB) on the internal disk, not the one at
   `disk0s1`. Try each with `diskutil mount diskXsY` and `ls /Volumes/*/m1n1` until you
   see `boot.bin`. Running `sudo bash rehearse.sh` again also prints which one it is.
4. Put the saved boot file back (replace `/Volumes/EFI - FEDOR` with the mount point shown):
   ```sh
   cd "/Volumes/EFI - FEDOR/m1n1"
   sudo cp boot.bin boot.bin.siliconfan-bad
   sudo cp boot.bin.siliconfan-stock boot.bin
   cd / && diskutil unmount "/Volumes/EFI - FEDOR"
   ```
5. Restart and pick Fedora. It boots with the old device trees (no Neural Engine).
   Then do **A** in Fedora so a later kernel update doesn't bring the change back.

`boot.bin.old` (made by Fedora's `update-m1n1` on every change) is a second way back:
same steps with `boot.bin.old` instead of `boot.bin.siliconfan-stock`.

## C. Only if the Fedora volume's security policy was ever changed (not part of the normal path)
To undo it: start
recoveryOS (hold power → Options), open Terminal, pick the Fedora volume when asked, and run
```sh
csrutil enable
nvram -d boot-args
```
macOS's own security setting was never changed.
