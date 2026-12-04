"""SeqQC starter: file-size checks and optional raw-byte SHA-256, not sequencing QC."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re


def load_inputs(manifest_path, input_root):
    root = Path(input_root).resolve(strict=True)
    if not root.is_dir():
        raise ValueError("input_root must be an existing directory on the execution host")
    manifest = json.loads(Path(manifest_path).read_text(encoding="utf-8"))
    if manifest.get("schema_version") != "1.0.0":
        raise ValueError("unsupported input manifest schema")
    rows = manifest.get("inputs")
    if not isinstance(rows, list) or not 1 <= len(rows) <= 100_000:
        raise ValueError("manifest requires 1 to 100000 inputs")
    inputs = {}
    paths = set()
    for row in rows:
        input_id = row.get("input_id", "")
        relative = row.get("relative_path", "")
        size = row.get("expected_bytes")
        if not isinstance(input_id, str) or not re.fullmatch(r"input_[0-9]{6}", input_id) or input_id in inputs:
            raise ValueError("unsafe or duplicated input ID")
        if row.get("kind") not in ("fastq", "bam", "cram") or type(size) is not int or size < 0:
            raise ValueError("invalid input kind or byte count")
        if not isinstance(relative, str) or not relative or "\\" in relative or any(ord(c) < 32 or ord(c) == 127 for c in relative):
            raise ValueError("unsupported input path")
        parts = relative.split("/")
        if any(p in ("", ".", "..") for p in parts) or Path(relative).is_absolute():
            raise ValueError("input path must be a relative descendant")
        path = (root / relative).resolve(strict=True)
        if not path.is_relative_to(root) or path in paths or not path.is_file():
            raise ValueError("input escapes root, is duplicated, or is not a regular file")
        if path.stat().st_size != size:
            raise ValueError(f"{input_id}: size changed since discovery; rescan and export again")
        paths.add(path)
        inputs[input_id] = {**row, "execution_path": str(path)}
    return inputs


def inspect_file(path, output, input_id, kind, expected_size, compute_sha256=False):
    if not re.fullmatch(r"input_[0-9]{6}", input_id) or kind not in ("fastq", "bam", "cram"):
        raise ValueError("unsafe input identity")
    if type(expected_size) is not int or expected_size < 0 or type(compute_sha256) is not bool:
        raise ValueError("invalid inspection settings")
    path, output = Path(path), Path(output)
    digest = hashlib.sha256() if compute_sha256 else None
    with path.open("rb") as handle:
        before = os.fstat(handle.fileno())
        if not path.is_file() or before.st_size != expected_size:
            raise ValueError(f"{input_id}: input size does not match the discovery snapshot")
        if digest is not None:
            while chunk := handle.read(1024 * 1024):
                digest.update(chunk)
        after = os.fstat(handle.fileno())
        current = path.stat()
    identity = lambda stat: (stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns)
    if identity(before) != identity(after) or identity(after) != identity(current):
        raise ValueError(f"{input_id}: input changed during inspection")
    record = {"schema_version": "1.0.0", "input_id": input_id, "kind": kind,
              "bytes": after.st_size, "sha256": "sha256:" + digest.hexdigest() if digest else None,
              "status": "input_size_checked_and_hashed" if digest else "input_size_checked",
              "analysis_performed": False}
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = output.with_name(output.name + ".tmp")
    try:
        temporary.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
        temporary.replace(output)
    finally:
        temporary.unlink(missing_ok=True)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--id", required=True)
    parser.add_argument("--kind", choices=["fastq", "bam", "cram"], required=True)
    parser.add_argument("--expected-size", type=int, required=True)
    parser.add_argument("--sha256", choices=["0", "1"], default="0")
    args = parser.parse_args()
    inspect_file(args.input, args.output, args.id, args.kind, args.expected_size, args.sha256 == "1")


if __name__ == "__main__":
    main()
