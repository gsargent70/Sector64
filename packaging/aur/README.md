# Arch User Repository packages

Ready for the AUR, and not on it yet: that needs an account there.

- `sector64-bin` installs the release tarball's programs.
- `sector64` builds them from the release's source.

Both install the window, the command-line tools, the launcher, icon, file
types, man pages and completions under `/usr`. Only one can be installed at
a time.

After each release:

```sh
sh packaging/aur/update.sh 1.0.26    # version, checksums and .SRCINFO
```

Try it in a scratch folder (this builds a package and installs nothing):

```sh
cd packaging/aur/sector64-bin
BUILDDIR=/tmp/aur PKGDEST=/tmp/aur SRCDEST=/tmp/aur makepkg -f
```

Commit the result here. With an AUR account, clone
`ssh://aur@aur.archlinux.org/<package>.git`, set its `user.email` to the
noreply address, copy `PKGBUILD` and `.SRCINFO` in, commit and push. The
first push makes the package.
