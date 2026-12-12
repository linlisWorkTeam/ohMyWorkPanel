"""Run inside the Web Runner. Paths and operation names are private application data."""
import fcntl
import json
import os
import stat
import sys
from contextlib import contextmanager


@contextmanager
def directory(parts, create=True):
    flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
    fd = os.open("/workspace", flags)
    try:
        for name in parts:
            if not name or name in (".", "..") or "/" in name:
                raise ValueError("invalid directory component")
            if create:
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


def write_text(parent, name, text, header=""):
    flags = os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CREAT | os.O_WRONLY
    fd = os.open(name, flags, 0o660, dir_fd=parent)
    with os.fdopen(fd, "wb") as output:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            raise ValueError("expected a regular workspace file with a single link")
        fcntl.flock(fd, fcntl.LOCK_EX)
        if os.lseek(fd, 0, os.SEEK_END) == 0:
            text = header + text
        output.write(text.encode("utf-8"))


def migrate(legacy):
    # Only inspect a pre-existing regular file. Both names are relative to the
    # same pinned rules directory, and a single rename preserves the old bytes.
    name = b"group-announcement.mdc"
    backup = name + b".ohmyworkpanel.bak"
    try:
        with directory([".cursor", "rules"], create=False) as parent:
            flags = os.O_NOFOLLOW | os.O_NONBLOCK | os.O_RDONLY
            fd = os.open(name, flags, dir_fd=parent)
            with os.fdopen(fd, "rb") as source:
                info = os.fstat(fd)
                if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                    return "unsafe"
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                expected = [text.encode("utf-8") for text in legacy if text]
                if not any(len(raw) == info.st_size for raw in expected):
                    return "custom"
                if source.read(info.st_size + 1) not in expected:
                    return "custom"
                # os.rename can silently replace a user's earlier backup.
                # Require Linux RENAME_NOREPLACE or leave the file in place.
                import ctypes
                rename = ctypes.CDLL(None, use_errno=True).renameat2
                rename.argtypes = [
                    ctypes.c_int, ctypes.c_char_p, ctypes.c_int,
                    ctypes.c_char_p, ctypes.c_uint,
                ]
                current = os.stat(name, dir_fd=parent, follow_symlinks=False)
                if (not os.path.samestat(info, current) or current.st_nlink != 1
                        or info.st_ctime_ns != current.st_ctime_ns):
                    return "unsafe"
                if rename(parent, name, parent, backup, 1) != 0:
                    err = ctypes.get_errno()
                    raise OSError(err, os.strerror(err))
                return "backed_up"
    except FileNotFoundError:
        return "absent"
    except FileExistsError:
        return "conflict"
    except (OSError, AttributeError):
        return "unsafe"


def main(request):
    operation = request["operation"]
    if operation == "migrate":
        print(migrate(request["legacy"]))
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
