#!/usr/bin/env python3
"""Stage the target Turing/Ampere boot assets from NVIDIA 620.85.02 source.

No installation or device access. Use an exact checkout of NVIDIA's published 620.85.02 sources.
This records individual source/output hashes and the declared source version. Existing different output is refused. --check performs no writes.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct

from extract_gsp_bindata import BOOTERS, booter, labels


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nvidia", required=True, type=Path)
    parser.add_argument("--out-dir", required=True, type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    version = args.nvidia / "version.mk"
    if not re.search(r"^NVIDIA_VERSION\s*:?=\s*620\.85\.02\s*$", version.read_text(), re.M):
        raise ValueError("Expected NVIDIA 620.85.02 source")
    gen = args.nvidia / "src/nvidia/generated"
    sources = [version]
    images = {}
    for name, symbol in BOOTERS.items():
        source = gen / f"g_bindata_kgspGetBinArchive{symbol}.c"
        sources.append(source)
        images[name] = booter(source)
    descriptors = {}
    for chip, suffix in (("TU102", ""), ("GA102", "_PROD")):
        source = gen / f"g_bindata_kgspGetBinArchiveGspRmBoot_{chip}.c"
        sources.append(source)
        data = labels(source)
        image = data[f"BINDATA_LABEL_UCODE_IMAGE{suffix}"]
        desc = data[f"BINDATA_LABEL_UCODE_DESC{suffix}"]
        version_expected, length_expected = (4, 76) if chip == "TU102" else (5, 84)
        if len(desc) != length_expected:
            raise ValueError(f"Unexpected {chip} descriptor length")
        fields = struct.unpack(f"<{len(desc) // 4}I", desc)
        if fields[0] != version_expected:
            raise ValueError(f"Unexpected {chip} descriptor version")
        # rmRiscvUcode.h: manifest, monitorData and monitorCode offset/size pairs.
        for offset, length in ((fields[8], fields[9]), (fields[10], fields[11]), (fields[12], fields[13])):
            if offset + length > len(image):
                raise ValueError(f"{chip} descriptor extends past image")
        name = f"gsp_rm_boot_{chip.lower()}"
        images[name + ".bin"] = image
        images[name + ".desc.bin"] = desc
        descriptors[chip] = {
            "version": fields[0], "manifest_offset": fields[8],
            "data_offset": fields[10], "code_offset": fields[12],
            "descriptor_words": list(fields),
        }
    source = gen / "g_bindata_ksec2GetBinArchiveBlUcode_TU102.c"
    sources.append(source)
    images["falcon_bl_tu102.bin"] = labels(source)["BINDATA_LABEL_UCODE_IMAGE"]
    sources.append(args.nvidia / "src/nvidia/arch/nvalloc/common/inc/rmRiscvUcode.h")
    root = Path(__file__).resolve().parent.parent
    comparisons = {}
    for extracted, existing in (
        ("gsp_rm_boot_tu102.bin", "gsp_rm_boot_tu10x.bin"),
        ("gsp_rm_boot_ga102.bin", "gsp_rm_boot_ga102.bin"),
        ("falcon_bl_tu102.bin", "falcon_bl_tu102.bin"),
    ):
        old = root / "src/nvidia/src/gpu/ucode" / existing
        comparisons[extracted] = {"same_as_base_580_asset": images[extracted] == old.read_bytes(),
                                  "base_asset_sha256": sha(old.read_bytes())}
    manifest = {
        "artifact_format_version": 1, "nvidia_version": "620.85.02",
        "sources": [{"source_relative_name": str(p.relative_to(args.nvidia)), "sha256": sha(p.read_bytes())} for p in sources],
        "artifacts": [{"relative_name": name, "bytes": len(data), "sha256": sha(data)} for name, data in images.items()],
        "bootloader_descriptors": descriptors, "baseline_comparisons": comparisons,
        "scope": "Exact build inputs; extraction does not establish runtime selection or hardware qualification",
    }
    # Validate every existing file before writing any new output.
    for name, data in images.items():
        path = args.out_dir / name
        if path.exists() and path.read_bytes() != data:
            raise ValueError(f"Existing asset differs: {path}")
        if args.check and not path.is_file():
            raise ValueError(f"Missing staged asset: {path}")
    receipt = args.out_dir / "manifest.json"
    if receipt.exists() and json.loads(receipt.read_text()) != manifest:
        raise ValueError(f"Existing manifest differs: {receipt}")
    if args.check:
        if not receipt.is_file():
            raise ValueError(f"Missing manifest: {receipt}")
    else:
        args.out_dir.mkdir(parents=True, exist_ok=True)
        for name, data in images.items():
            (args.out_dir / name).write_bytes(data)
        receipt.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{'Checked' if args.check else 'Staged'} {len(images)} matching boot assets")


if __name__ == "__main__":
    main()
