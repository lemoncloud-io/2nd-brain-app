# Third-party notices

Doki ships the following third-party programs next to the app. Each keeps its own license.

## Git

- What: Git 2.53.0, the build published by dugite-native release `v2.53.0-4`
  (`dugite-native-v2.53.0-4098283-macOS-arm64.tar.gz` on macOS, `dugite-native-v2.53.0-4098283-windows-x64.tar.gz` on Windows).
  Doki runs it as a separate program to keep the vault history.
- Changes made by Doki: Doki does not change Git's source code. It removes files from the published build
  (Git Credential Manager, and on macOS the links named after built-in commands, such as `git-add`, that point to `git`)
  and, on macOS, re-signs the executables with Doki's code signature.
- Where in the app: `resources/git/<target>/`
- License: GNU General Public License version 2 — full text in `git-COPYING.txt` next to this file.
  On Windows the bundle also carries the MinGit license list in `resources/git/win32-x64/LICENSE.txt`.
- Source code:
  - Git: https://github.com/git/git/tree/v2.53.0
  - Build scripts that produced the bundled binaries, with any changes they apply to Git:
    https://github.com/desktop/dugite-native/tree/v2.53.0-4
  - Written offer: for three years after the last distribution of this version, LemonCloud will give any third party
    a complete machine-readable copy of the corresponding source code, on a medium customarily used for software
    interchange, for a charge no more than the cost of physically performing the distribution.
    Ask through https://lemoncloud.io.

## Git LFS

- What: Git LFS 3.7.1, included in the same dugite-native build (`git-lfs` next to Git).
- License: MIT — full text in `git-lfs-LICENSE.md` next to this file.
- Source code: https://github.com/git-lfs/git-lfs/tree/v3.7.1
