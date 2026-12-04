"""Qualify generated synthetic starters; optionally run installed workflow engines."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture_root", type=Path)
    parser.add_argument("--run-engines", action="store_true")
    args = parser.parse_args()
    packages = list(args.fixture_root.glob("SeqQC-workflows-*"))
    assert len(packages) == 1
    package = packages[0].resolve()
    first = package / "nextflow"
    spec = importlib.util.spec_from_file_location("inspect_input", first / "scripts/inspect_input.py")
    helper = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(helper)
    config = json.loads((first / "config.json").read_text(encoding="utf-8"))
    rows = helper.load_inputs(first / "inputs.json", config["input_root"])
    assert len(rows) == 9
    assert {row["kind"] for row in rows.values()} == {"fastq", "bam", "cram"}
    assert all(row["pairing_confirmed"] is False for row in rows.values())
    assert {row["pairing_status"] for row in rows.values()} >= {"paired_candidate", "missing_mate", "ambiguous_duplicate_mate"}
    expected = {}
    for input_id, row in rows.items():
        path = Path(row["execution_path"])
        record = helper.inspect_file(path, args.fixture_root / "helper-output" / f"{input_id}.json", input_id, row["kind"], row["expected_bytes"], True)
        assert record["bytes"] == path.stat().st_size
        assert record["sha256"] == "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
        assert record["analysis_performed"] is False
        expected[input_id] = record
    row = next(iter(rows.values()))
    try:
        helper.inspect_file(row["execution_path"], args.fixture_root / "must-not-exist.json", row["input_id"], row["kind"], row["expected_bytes"] + 1)
        raise AssertionError("changed-size inspection did not fail")
    except ValueError:
        assert not (args.fixture_root / "must-not-exist.json").exists()
    bad = json.loads((first / "inputs.json").read_text(encoding="utf-8"))
    bad["inputs"][0]["relative_path"] = "../outside.fastq"
    badfile = args.fixture_root / "bad-manifest.json"
    badfile.write_text(json.dumps(bad), encoding="utf-8")
    try:
        helper.load_inputs(badfile, config["input_root"])
        raise AssertionError("escaping manifest path did not fail")
    except ValueError:
        pass
    if args.run_engines:
        env = dict(os.environ, NXF_OFFLINE="true", NXF_DISABLE_CHECK_LATEST="true", NXF_ANSI_LOG="false")
        for name, command in [("nextflow", ["bash", "run.sh"]), ("snakemake", ["bash", "run.sh"])]:
            directory = package / name
            if name == "snakemake":
                subprocess.run(command + ["--dry-run"], cwd=directory, env=env, check=True)
            subprocess.run(command, cwd=directory, env=env, check=True)
            inventory = directory / "results/inventory"
            records = {path.stem: json.loads(path.read_text(encoding="utf-8")) for path in inventory.glob("*.json")}
            assert records == expected, name
            # Cached/resumable reruns must preserve the output set and content.
            subprocess.run(command + (["-resume"] if name == "nextflow" else []), cwd=directory, env=env, check=True)
            assert {path.stem: json.loads(path.read_text(encoding="utf-8")) for path in inventory.glob("*.json")} == expected
            # Changing a content-affecting option must invalidate cached results.
            configfile = directory / "config.json"
            settings = json.loads(configfile.read_text(encoding="utf-8"))
            settings["compute_sha256"] = False
            configfile.write_text(json.dumps(settings), encoding="utf-8")
            subprocess.run(command + (["-resume"] if name == "nextflow" else []), cwd=directory, env=env, check=True)
            unhashed = {path.stem: json.loads(path.read_text(encoding="utf-8")) for path in inventory.glob("*.json")}
            assert unhashed == {key: dict(record, sha256=None, status="input_size_checked") for key, record in expected.items()}, name
        print("PASS: Nextflow and Snakemake generated projects executed and produced matching inventories; dry run and resume/rerun passed.")
    print("PASS: all nine recursive input records, proposal states, file-size/SHA checks, path-escape rejection and helper failure handling.")


if __name__ == "__main__":
    main()
