"""Pure-stdlib ELF64 and report-check helpers for PF ROM descriptor transform/validation oracles."""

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
discover_rm_object = _CORE.discover_rm_object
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
    thunk_rax_addr: int,
) -> tuple[bytearray, bytes]:
    """Relocate selected .text spans with .text/.rodata/indirect_thunk_rax targets."""
    return _link_rom_functions(
        parsed,
        names,
        text_base=text_base,
        rodata_base=rodata_base,
        thunk_rax_addr=thunk_rax_addr,
        allowed_rel_types=(2,),
    )


__all__ = [
    "DIGEST",
    "ROOT",
    "_canonical_json",
    "discover_rm_object",
    "link_rom_functions",
    "parse_elf64_rm_object",
    "require",
    "require_unicorn",
    "write_or_check_json",
    "write_or_check_text",
]
