"""Check the CPU type in every shipped desktop executable before upload."""

from pathlib import Path
import sys
import tarfile
import zipfile


def check_binary(stream, name, host):
    header = stream.read(4096)
    arch, platform = host.split("-", 1)
    if platform == "pc-windows-msvc":
        # The DOS header points to the PE signature and COFF machine field.
        offset = int.from_bytes(header[60:64], "little")
        machine = {"x86_64": 0x8664, "aarch64": 0xAA64}[arch]
        valid = header.startswith(b"MZ") and header[offset : offset + 6] == (
            b"PE\0\0" + machine.to_bytes(2, "little")
        )
    elif platform == "unknown-linux-gnu":
        machine = {"x86_64": 62, "aarch64": 183}[arch]
        valid = (
            header.startswith(b"\x7fELF\x02\x01")
            and header[18:20] == machine.to_bytes(2, "little")
        )
    elif host == "aarch64-apple-darwin":
        # A thin little-endian 64-bit Mach-O image with CPU_TYPE_ARM64.
        valid = header.startswith(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01")
    else:
        raise ValueError(f"Unsupported host {host}")
    if not valid:
        raise ValueError(f"{name} does not match {host}")


def check(dist, host, version):
    base = f"notum-{version}-{host}"
    if host.endswith("-pc-windows-msvc"):
        with zipfile.ZipFile(dist / f"{base}.zip") as bundle:
            for name in ("notum.exe", "notum-editor.exe"):
                with bundle.open(f"{base}/{name}") as binary:
                    check_binary(binary, name, host)
        with (dist / f"{base}.exe").open("rb") as binary:
            check_binary(binary, f"{base}.exe", host)
    else:
        names = ["notum", "notum-editor"]
        if host == "aarch64-apple-darwin":
            names.append("Notum.app/Contents/MacOS/notum-editor")
        with tarfile.open(dist / f"{base}.tar.gz") as bundle:
            for name in names:
                with bundle.extractfile(f"{base}/{name}") as binary:
                    check_binary(binary, name, host)


if __name__ == "__main__":
    check(Path("build/dist"), *sys.argv[1:])
