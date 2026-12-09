"""Run inside the Web Runner. Paths and operation names are private application data."""
import fcntl
import json
import os
import stat
import sys
from contextlib import contextmanager


@contextmanager
def directory(parts):
    flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
    fd = os.open("/workspace", flags)
    try:
        for name in parts:
            if not name or name in (".", "..") or "/" in name:
                raise ValueError("invalid directory component")
            try:
                os.mkdir(name, 0o770, dir_fd=fd)
            except FileExistsError:
                pass
            child = os.open(name, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        yield fd
    finally:
        os.close(fd)


def write_text(parent, name, text, header="", replace=False):
    flags = os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CREAT | os.O_WRONLY
    fd = os.open(name, flags, 0o660, dir_fd=parent)
    with os.fdopen(fd, "wb") as output:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            raise ValueError("expected a regular workspace file with a single link")
        fcntl.flock(fd, fcntl.LOCK_EX)
        if replace:
            os.ftruncate(fd, 0)
        if os.lseek(fd, 0, os.SEEK_END) == 0:
            text = header + text
        output.write(text.encode("utf-8"))


def main(request):
    operation = request["operation"]
    if operation == "announcement":
        with directory([".cursor", "rules"]) as fd:
            if request["text"]:
                write_text(fd, "group-announcement.mdc", request["text"], replace=True)
            else:
                try:
                    os.unlink("group-announcement.mdc", dir_fd=fd)
                except FileNotFoundError:
                    pass
        return
    if operation not in ("experience", "member"):
        raise ValueError("unknown workspace operation")
    text = request.get("text", "")
    with directory([".ohmyworkpanel", "memory"]) as fd:
        write_text(fd, "group.md", text, "# Group memory\n")
    member = request.get("member")
    if member is not None:
        parts = [".ohmyworkpanel", "agents", member]
        with directory(parts + ["scratch"]):
            pass
        with directory(parts) as fd:
            write_text(fd, "memory.md", text, "# Agent memory\n")


if __name__ == "__main__":
    main(json.load(sys.stdin))
