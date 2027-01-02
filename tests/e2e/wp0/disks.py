# SPDX-License-Identifier: AGPL-3.0-only
"""A small disk of its own, and a file on it that takes the space. Linux only, for root
or who may use sudo without a password, as on the runners.
"""

# The commands come from the PATH.
# ruff: noqa: S603

import errno
import os
import subprocess
from pathlib import Path

SUDO = [] if os.geteuid() == 0 else ["sudo"]


class Disk:
    """A file system of `megabytes` on the empty directory `at`, in a file next to it that
    takes up no more than what is written to it.
    """

    def __init__(self, at, megabytes):
        self.at, self.filler = Path(at), Path(at) / "filler"
        image = Path(f"{at}.img")
        self.at.mkdir(parents=True, exist_ok=True)
        image.touch()
        os.truncate(image, megabytes * 1_000_000)
        # Nothing is kept for root, who would otherwise never see it full.
        self._as_root("mkfs.ext4", "-q", "-F", "-m", "0", image)
        self._as_root("mount", "-o", "loop", image, self.at)
        self._as_root("chown", f"{os.getuid()}:{os.getgid()}", self.at)
        self._as_root("rmdir", self.at / "lost+found")

    @staticmethod
    def _as_root(*command):
        subprocess.run([*SUDO, *map(str, command)], check=True, capture_output=True)

    @property
    def is_full(self):
        return self.filler.exists()

    def fill(self, left=0):
        """Leaves about `left` bytes, and gives how many there are."""
        self.free()
        size = 0
        file = os.open(self.filler, os.O_WRONLY | os.O_CREAT, 0o600)
        try:
            # It takes the blocks without writing to them.
            for step in (64 << 20, 1 << 20, 64 << 10, 4 << 10):
                while self._is_there(file, size, step):
                    size += step
            os.ftruncate(file, max(0, size - left))
        finally:
            os.close(file)
        now = os.statvfs(self.at)
        return now.f_bavail * now.f_frsize

    @staticmethod
    def _is_there(file, size, step):
        try:
            os.posix_fallocate(file, size, step)
        except OSError as error:
            if error.errno != errno.ENOSPC:
                raise
            return False
        return True

    def free(self):
        self.filler.unlink(missing_ok=True)

    def close(self):
        # Who was just killed may hold it for a moment.
        self._as_root("umount", "--lazy", self.at)
