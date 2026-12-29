#!/usr/bin/env python3
"""Verify that MatchRecorderCore.dll has the ABI exports and valid TLS code.

This guards against both unintended exports (which shift export ordinals) and
the MinGW/binutils regression that emitted base relocations for local-exec TLS
offsets, corrupting `lea` displacements when the DLL is loaded away from its
preferred base.
"""

from __future__ import annotations

import struct
import sys
from pathlib import Path

EXPECTED_EXPORTS = [
    (1, "UNI2_AddonInit"),
    (2, "UNI2_AddonShutdown"),
]
IMAGE_FILE_MACHINE_I386 = 0x014C
PE32_MAGIC = 0x010B
IMAGE_DIRECTORY_ENTRY_EXPORT = 0
IMAGE_DIRECTORY_ENTRY_BASERELOC = 5
IMAGE_REL_BASED_HIGHLOW = 3
IMAGE_SCN_MEM_EXECUTE = 0x20000000


class VerificationError(Exception):
    pass


def u16(data: bytes, offset: int) -> int:
    if offset < 0 or offset + 2 > len(data):
        raise VerificationError(f"truncated read at offset 0x{offset:x}")
    return struct.unpack_from("<H", data, offset)[0]


def u32(data: bytes, offset: int) -> int:
    if offset < 0 or offset + 4 > len(data):
        raise VerificationError(f"truncated read at offset 0x{offset:x}")
    return struct.unpack_from("<I", data, offset)[0]


def utf8z(data: bytes, offset: int) -> str:
    end = data.find(b"\0", offset)
    if end < 0:
        raise VerificationError(f"unterminated string at offset 0x{offset:x}")
    return data[offset:end].decode("utf-8", errors="strict")


def verify(path: Path) -> None:
    data = path.read_bytes()
    if len(data) < 0x40 or data[:2] != b"MZ":
        raise VerificationError("missing DOS/PE header")
    pe_offset = u32(data, 0x3C)
    if data[pe_offset : pe_offset + 4] != b"PE\0\0":
        raise VerificationError("missing PE signature")

    machine = u16(data, pe_offset + 4)
    section_count = u16(data, pe_offset + 6)
    optional_header_size = u16(data, pe_offset + 20)
    if machine != IMAGE_FILE_MACHINE_I386:
        raise VerificationError(f"unexpected machine 0x{machine:04x}; expected i386")
    optional = pe_offset + 24
    if u16(data, optional) != PE32_MAGIC:
        raise VerificationError("not a PE32 (32-bit) image")
    image_base = u32(data, optional + 28)
    size_of_image = u32(data, optional + 56)
    directory_count = u32(data, optional + 92)
    if directory_count <= IMAGE_DIRECTORY_ENTRY_BASERELOC:
        raise VerificationError("PE optional header has too few data directories")
    directories = optional + 96

    section_table = optional + optional_header_size
    sections: list[tuple[int, int, int, int]] = []
    for index in range(section_count):
        entry = section_table + index * 40
        virtual_size = u32(data, entry + 8)
        virtual_address = u32(data, entry + 12)
        raw_size = u32(data, entry + 16)
        raw_pointer = u32(data, entry + 20)
        characteristics = u32(data, entry + 36)
        sections.append(
            (virtual_address, min(max(virtual_size, raw_size), raw_size), raw_pointer, characteristics)
        )

    def section_for_rva(rva: int) -> tuple[int, int, int, int] | None:
        for section in sections:
            virtual_address, raw_size, raw_pointer, characteristics = section
            if virtual_address <= rva < virtual_address + raw_size:
                return section
        return None

    def map_rva(rva: int) -> int:
        section = section_for_rva(rva)
        if section is None:
            raise VerificationError(f"RVA 0x{rva:x} is not backed by file data")
        virtual_address, _, raw_pointer, _ = section
        return raw_pointer + (rva - virtual_address)

    export_rva = u32(data, directories + IMAGE_DIRECTORY_ENTRY_EXPORT * 8)
    export_size = u32(data, directories + IMAGE_DIRECTORY_ENTRY_EXPORT * 8 + 4)
    if export_rva == 0 or export_size == 0:
        raise VerificationError("missing export directory")
    export = map_rva(export_rva)
    ordinal_base = u32(data, export + 16)
    function_count = u32(data, export + 20)
    name_count = u32(data, export + 24)
    function_table = map_rva(u32(data, export + 28))
    name_table = map_rva(u32(data, export + 32))
    ordinal_table = map_rva(u32(data, export + 36))

    named_exports: dict[int, tuple[str, int]] = {}
    for index in range(name_count):
        name_rva = u32(data, name_table + index * 4)
        name = utf8z(data, map_rva(name_rva))
        ordinal_index = u16(data, ordinal_table + index * 2)
        if ordinal_index >= function_count:
            raise VerificationError(f"export {name} has an out-of-range ordinal index")
        ordinal = ordinal_base + ordinal_index
        export_function_rva = u32(data, function_table + ordinal_index * 4)
        if export_function_rva == 0:
            raise VerificationError(f"export {name} points at an empty function slot")
        if ordinal in named_exports:
            raise VerificationError(f"duplicate export ordinal {ordinal}")
        named_exports[ordinal] = (name, export_function_rva)

    exports = [(ordinal, name) for ordinal, (name, _) in sorted(named_exports.items())]
    if exports != EXPECTED_EXPORTS:
        raise VerificationError(f"unexpected exports {exports}; expected {EXPECTED_EXPORTS}")
    if function_count != len(EXPECTED_EXPORTS):
        raise VerificationError(
            f"export address table has {function_count} entries; expected {len(EXPECTED_EXPORTS)}"
        )
    for ordinal, (name, function_rva) in named_exports.items():
        section = section_for_rva(function_rva)
        if section is None or not (section[3] & IMAGE_SCN_MEM_EXECUTE):
            raise VerificationError(f"export {name} (ordinal {ordinal}) is not in executable code")

    reloc_rva = u32(data, directories + IMAGE_DIRECTORY_ENTRY_BASERELOC * 8)
    reloc_size = u32(data, directories + IMAGE_DIRECTORY_ENTRY_BASERELOC * 8 + 4)
    bad_relocations: list[tuple[int, int]] = []
    image_end = image_base + size_of_image
    if reloc_rva and reloc_size:
        reloc_table = map_rva(reloc_rva)
        reloc_end = reloc_table + reloc_size
        if reloc_end > len(data):
            raise VerificationError("base relocation directory extends past end of file")
        cursor = reloc_table
        while cursor < reloc_end:
            page_rva = u32(data, cursor)
            block_size = u32(data, cursor + 4)
            if block_size < 8 or cursor + block_size > reloc_end:
                raise VerificationError("malformed base relocation block")
            entry_count = (block_size - 8) // 2
            for index in range(entry_count):
                entry = u16(data, cursor + 8 + index * 2)
                if entry >> 12 != IMAGE_REL_BASED_HIGHLOW:
                    continue
                target_rva = page_rva + (entry & 0x0FFF)
                section = section_for_rva(target_rva)
                if section is None:
                    raise VerificationError(
                        f"base relocation target RVA 0x{target_rva:x} is not backed by a section"
                    )
                target_offset = section[2] + (target_rva - section[0])
                value = u32(data, target_offset)
                # Every HIGHLOW relocation in this DLL must adjust an image pointer.
                # Broken MinGW/binutils releases (2.38 and 2.41 are known bad) emit
                # base relocations for local-exec TLS offsets and other small
                # constants. At load time the loader adds the image base delta to
                # those values, corrupting the TLS accessors and crashing AddonInit.
                if not (image_base <= value < image_end):
                    bad_relocations.append((target_rva, value))
            cursor += block_size

    if bad_relocations:
        sample = ", ".join(
            f"RVA 0x{address:x} -> 0x{value:x}" for address, value in bad_relocations[:8]
        )
        raise VerificationError(
            f"{len(bad_relocations)} base relocations point outside the image "
            f"(image base 0x{image_base:x}, end 0x{image_end:x}): {sample}; "
            "this is the MinGW/binutils TLS relocation corruption bug - "
            "rebuild with binutils 2.44 or newer"
        )

    print(f"OK: {path} is PE32 i386 with exports {[name for _, name in exports]}")
    print("   all base relocations point inside the image (no corrupt TLS offsets)")


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(f"usage: {argv[0]} <dll>", file=sys.stderr)
        return 2
    try:
        verify(Path(argv[1]))
    except (OSError, VerificationError, UnicodeDecodeError, struct.error) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
