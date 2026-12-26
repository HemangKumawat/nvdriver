"""Pure-stdlib ELF64 and report-check helpers for PF ROM source, cache, and ACPI oracles."""

from __future__ import annotations

from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# Minimal per-wrapper sibling loader (AGENTS.md §4): each standalone helper may be loaded
# via spec_from_file_location without tools/ on sys.path and must bind its own checkout's
# sibling _pf_rom_oracle_core.py without mutating sys.path or aliasing sys.modules.
_CORE_PATH = Path(__file__).resolve().with_name("_pf_rom_oracle_core.py")
_SPEC = spec_from_file_location(f"{__name__}._core", _CORE_PATH)
if _SPEC is None or _SPEC.loader is None:
    raise ImportError(f"Unable to load {_CORE_PATH}")
_CORE = module_from_spec(_SPEC)
_SPEC.loader.exec_module(_CORE)

DIGEST = _CORE.DIGEST
_canonical_json = _CORE._canonical_json
build_sample_rom_image = _CORE.build_sample_rom_image
discover_rm_object = _CORE.discover_rm_object
fnv64 = _CORE.fnv64
_link_rom_functions = _CORE.link_rom_functions
parse_elf64_rm_object = _CORE.parse_elf64_rm_object
require = _CORE.require
require_unicorn = _CORE.require_unicorn
write_or_check_json = _CORE.write_or_check_json
write_or_check_text = _CORE.write_or_check_text


def link_rom_functions(
    parsed: dict,
    names: list[str],
    *,
    text_base: int,
    rodata_base: int,
    bss_base: int = 0x70000000,
    data_base: int | None = None,
    thunk_rax_addr: int,
    acpi_method_addr: int | None = None,
) -> tuple[bytearray, bytes]:
    """Relocate selected .text spans with .text/.rodata/.bss/(optional .data) and hooks."""
    return _link_rom_functions(
        parsed,
        names,
        text_base=text_base,
        rodata_base=rodata_base,
        bss_base=bss_base,
        data_base=data_base,
        thunk_rax_addr=thunk_rax_addr,
        acpi_method_addr=acpi_method_addr,
        allowed_rel_types=(2, 4),
    )


__all__ = [
    "DIGEST",
    "ROOT",
    "_canonical_json",
    "build_sample_rom_image",
    "discover_rm_object",
    "fnv64",
    "link_rom_functions",
    "parse_elf64_rm_object",
    "require",
    "require_unicorn",
    "write_or_check_json",
    "write_or_check_text",
]
